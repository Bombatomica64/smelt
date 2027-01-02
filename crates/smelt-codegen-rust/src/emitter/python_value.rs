//! Conversions of a Python value of no static type ([`Type::PyValue`], the
//! runtime's `SmeltPyValue`): what an `Any` or an `object` slot holds.
//!
//! * A typed value goes in through the runtime's `SmeltPyTyped`, which stores
//!   it as itself. That never fails.
//! * It comes out at a declared type through a checked read, which raises
//!   `TypeError` for a value of another type. The frontend asks for the read
//!   (`Rvalue::PyValueRead`), so its error reaches an enclosing `try`; a read
//!   the coercion ladder reaches inside an adapter raises through the panic
//!   route, as every raise in an adapter does.
//! * Between a Python value and the erased `SmeltUnknown` there is one
//!   function, [`FunctionEmitter::python_value_crossing`]. It renders a named
//!   call and records why the other side is erased. A conversion between two
//!   types that crosses though neither type is erased is a defect of this
//!   crate, and an internal error.

use std::collections::HashSet;

use smelt_hir::{
    BinOp, ErasureReason, Language, PyEnumData, PyInstanceTarget, PyValueMeasure, PyValueOp,
    Symbol, Type, TypeId,
};
use smelt_mir::{Constant, Mir, MirClassProtocol, MirFunction, Operand};

use super::call::RenderedCall;
use super::render_scope::RenderScope;
use super::representation::Erased;
use super::{EmitContext, EmitError, FunctionEmitter, Need};
use crate::class_polymorphism::{DescendantHandle, descendant_handles};
use crate::contract::{
    PYTHON_TESTED_READ_FN, PYTHON_VALUE_FROM_ERASED_FN, PYTHON_VALUE_INTO_ERASED_FN,
    PYTHON_VALUE_INTO_JS_FN, PYTHON_VALUE_READ_FN, PYTHON_VALUE_STORE_FN,
};
use crate::runtime_demand::RuntimeDemand;
use crate::rust::RustExpr;

/// Which way a value crosses between `SmeltPyValue` and `SmeltUnknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum PythonCrossing {
    /// A Python value goes into an erased slot.
    IntoErased,
    /// An erased value goes into a Python slot.
    FromErased,
}

/// How a value enters or leaves a Python value of no static type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum PythonStep {
    /// Between it and the erased value.
    Cross(PythonCrossing),
    /// Out of it at a type of its own, which raises for a value of another.
    Read,
    /// Into it from a type of its own.
    Store,
}

/// How Python compares two values of which one has no static type of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum PythonValueEquality {
    /// `==` of two values of a type parameter, by the type argument.
    Argument,
    /// `==`, by the types the values have at run time.
    Contents,
    /// `is`.
    Identity,
    /// `value is None` of a value of no static type.
    IsNone,
}

/// Why the text being rendered may move a value between the two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::emitter) enum PythonCrossingState {
    /// No conversion between two types is open. An operation that erases its
    /// operand here takes erased operands, and that is the reason.
    #[default]
    Operation,
    /// A conversion one of whose types is erased, and why it is.
    Because(ErasureReason),
    /// The adapter to the erased runtime a type's own impl gives a generic
    /// bound. Its answer is also read by name (`value.sides` of a union), so
    /// an object stays a JavaScript object there.
    Adapter,
    /// A conversion neither of whose types is erased.
    Unexplained,
}

/// The open state for crossings; it closes when dropped.
pub(in crate::emitter) struct PythonCrossingScope<'a> {
    /// The context holding the reason.
    context: &'a EmitContext,
    /// The state that was open before.
    outer: PythonCrossingState,
}

impl Drop for PythonCrossingScope<'_> {
    fn drop(&mut self) {
        self.context.python_crossing.set(self.outer);
    }
}

/// A Python value held by a record field, as the erased value a dynamic view
/// of the record answers.
pub(in crate::emitter) fn erased_field(value_text: &RustExpr) -> RustExpr {
    RustExpr::chain(format!(
        "{PYTHON_VALUE_INTO_ERASED_FN}({})",
        value_text.cloned_value().delimited()
    ))
}

impl FunctionEmitter<'_> {
    /// Whether a value of type `ty` holds a [`Type::PyValue`] anywhere.
    pub(in crate::emitter) fn holds_python_value(&self, ty: TypeId) -> bool {
        self.context.demand().has(Need::PyValue)
            && self
                .find_component(ty, |found| matches!(found, Type::PyValue).then_some(()))
                .is_some()
    }

    /// Whether `ty` is a type whose JavaScript value forgets its Python kind:
    /// an `int` becomes a number, an instance, a list or a tuple an object. A
    /// `bool`, a `float` and a `str` keep theirs. Everything inside it has to
    /// be a Python type as well, or it has no Python value.
    fn loses_python_kind(&self, ty: TypeId) -> bool {
        let has_no_python_value = |found: &Type| {
            matches!(
                found,
                Type::Future(_) | Type::Never | Type::IndexedAccess { .. }
            ) || matches!(found, Type::Class { name, .. }
                if !self.mir.classes.iter().any(|class| class.name == *name))
        };
        match self.mir.types.get(ty) {
            Some(Type::PyInt) => true,
            Some(Type::Union(_)) if self.concrete_union_members(ty).is_none() => false,
            Some(
                Type::List(_)
                | Type::Dict(_, _)
                | Type::Set(_)
                | Type::JsMap(_, _)
                | Type::Tuple(_)
                | Type::Union(_)
                | Type::Class { .. },
            ) => {
                !self.is_erased_class_type(ty)
                    && self
                        .find_component(ty, |found| has_no_python_value(found).then_some(()))
                        .is_none()
            }
            _ => false,
        }
    }

    /// Whether `ty`, or the value an optional `ty` holds, loses its Python kind
    /// as a JavaScript value ([`Self::loses_python_kind`]).
    fn holds_python_kind(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::Optional(inner, _)) => self.holds_python_kind(*inner),
            _ => {
                self.loses_python_kind(ty)
                    || self
                        .find_component(ty, |found| matches!(found, Type::PyInt).then_some(()))
                        .is_some()
            }
        }
    }

    /// Whether a value of type `ty` is, or holds, one of a type parameter.
    pub(in crate::emitter) fn holds_type_param(&self, ty: TypeId) -> bool {
        self.find_component(ty, |found| {
            matches!(found, Type::TypeParam { .. }).then_some(())
        })
        .is_some()
    }

    /// The first answer `ask` gives for `ty` or a type inside it.
    pub(in crate::emitter) fn find_component<T>(
        &self,
        ty: TypeId,
        ask: impl Fn(&Type) -> Option<T>,
    ) -> Option<T> {
        let mut pending = vec![ty];
        let mut seen = HashSet::new();
        while let Some(current) = pending.pop() {
            if !seen.insert(current) {
                continue;
            }
            let Some(found) = self.mir.types.get(current) else {
                continue;
            };
            if let Some(answer) = ask(found) {
                return Some(answer);
            }
            pending.extend(found.children());
        }
        None
    }

    /// Why a value of exactly type `ty` is stored erased in `scope`; `None`
    /// when it keeps a Rust type of its own.
    pub(in crate::emitter) fn erased_reason(
        &self,
        ty: TypeId,
        scope: &RenderScope,
    ) -> Option<ErasureReason> {
        Some(match self.erased_at(ty, &scope.substitution()).ok()?? {
            Erased::Unknown => self.unknown_reason(),
            Erased::Parameter(_) => ErasureReason::ErasedGeneric,
            Erased::Union(_) => ErasureReason::ErasedUnion,
            Erased::Class(_) => ErasureReason::UnresolvedClass,
            Erased::TypeLevel => ErasureReason::TypeLevel,
            Erased::Never => ErasureReason::NeverValue,
        })
    }

    /// Why a `Type::Unknown` this body meets exists. In a crate with TypeScript
    /// it is that language's `unknown`, a value from outside Python's types.
    /// Python's own frontend makes one only for what no annotation types: the
    /// items of a bare `*args`, a `getattr` of an untyped object.
    fn unknown_reason(&self) -> ErasureReason {
        if self.function.language == Language::TypeScript
            || self
                .mir
                .functions
                .iter()
                .any(|function| function.language == Language::TypeScript)
        {
            return ErasureReason::ExternalType;
        }
        ErasureReason::MissingAnnotation
    }

    /// Opens the reason a conversion from `source` to `target` has to move a
    /// Python value across the erased runtime, when it has one: one side holds
    /// a Python value and the other is, or holds, an erased one.
    pub(in crate::emitter) fn open_python_crossing(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Option<PythonCrossingScope<'_>> {
        if source == target || !self.context.demand().has(Need::PyValue) {
            return None;
        }
        let reason_in = |ty: TypeId| {
            let mut pending = vec![ty];
            let mut seen = HashSet::new();
            while let Some(current) = pending.pop() {
                if !seen.insert(current) {
                    continue;
                }
                if let Some(reason) = self.erased_reason(current, scope) {
                    return Some(reason);
                }
                if let Some(found) = self.mir.types.get(current) {
                    pending.extend(found.children());
                }
            }
            None
        };
        let reason = if self.holds_python_value(source) {
            reason_in(target)
        } else if self.holds_python_value(target) {
            reason_in(source)
        } else if self.context.demand().has(Need::PyTypedParams) {
            // Keeps its class where an erased generic body asks for it
            // (`keeps_python_kind`), and comes back as the value it was.
            let reason = if self.holds_python_kind(source) {
                reason_in(target)
            } else if self.holds_python_kind(target) {
                reason_in(source)
            } else {
                None
            };
            return reason.map(|found| self.python_crossing_because(found));
        } else {
            return None;
        };
        match (reason, self.context.python_crossing.get()) {
            (Some(found), _) => Some(self.python_crossing_because(found)),
            // Part of a conversion that has a reason.
            (None, PythonCrossingState::Because(_) | PythonCrossingState::Adapter) => None,
            (None, _) => Some(self.enter_python_crossing(PythonCrossingState::Unexplained)),
        }
    }

    /// Opens `reason` for the crossings of the text rendered while the scope
    /// lives: an adapter to the erased runtime, or an argument of a function
    /// whose parameter is erased.
    pub(in crate::emitter) fn python_crossing_because(
        &self,
        reason: ErasureReason,
    ) -> PythonCrossingScope<'_> {
        self.enter_python_crossing(PythonCrossingState::Because(reason))
    }

    /// Opens the crossings of a type's own adapter to the erased runtime
    /// ([`PythonCrossingState::Adapter`]).
    pub(in crate::emitter) fn python_adapter_crossing(&self) -> PythonCrossingScope<'_> {
        self.enter_python_crossing(PythonCrossingState::Adapter)
    }

    /// Opens `state` until the returned scope drops.
    fn enter_python_crossing(&self, state: PythonCrossingState) -> PythonCrossingScope<'_> {
        PythonCrossingScope {
            context: self.context,
            outer: self.context.python_crossing.replace(state),
        }
    }

    /// The one rendering of a value that crosses between `SmeltPyValue` and
    /// `SmeltUnknown`: a named runtime call, recorded in the erasure report
    /// under the reason the enclosing conversion opened
    /// ([`Self::open_python_crossing`]).
    ///
    /// In a generic body the value is only carried, so it travels as itself
    /// and comes back as itself. TypeScript reads it by kind, so there it
    /// becomes the JavaScript value of its kind.
    pub(in crate::emitter) fn python_value_crossing(
        &self,
        value_text: &RustExpr,
        crossing: PythonCrossing,
    ) -> Result<RustExpr, EmitError> {
        let reason = match self.context.python_crossing.get() {
            PythonCrossingState::Because(reason) => reason,
            PythonCrossingState::Adapter => ErasureReason::ErasedGeneric,
            PythonCrossingState::Operation if self.function.language == Language::TypeScript => {
                ErasureReason::ExternalType
            }
            PythonCrossingState::Operation => ErasureReason::UntypedBuiltin,
            PythonCrossingState::Unexplained => {
                return Err(EmitError::new(
                    "internal: a Python value of no static type reached the erased runtime with no reason",
                ));
            }
        };
        self.note_backend_erasure(
            reason,
            match crossing {
                PythonCrossing::IntoErased => "a Python value carried by the erased runtime",
                PythonCrossing::FromErased => "a Python value read back from the erased runtime",
            }
            .to_owned(),
        );
        let function = match (crossing, reason) {
            (PythonCrossing::IntoErased, ErasureReason::ExternalType) => PYTHON_VALUE_INTO_JS_FN,
            (PythonCrossing::IntoErased, _) => PYTHON_VALUE_INTO_ERASED_FN,
            (PythonCrossing::FromErased, _) => PYTHON_VALUE_FROM_ERASED_FN,
        };
        Ok(RustExpr::chain(self.carrier_format(
            self.carrier()?,
            format_args!("{function}({})", value_text.cloned_value().delimited()),
        )))
    }

    /// How a value enters or leaves a Python value of no static type, when
    /// exactly one side IS one; `None` for every other pair, whose own rules
    /// convert what is inside them.
    pub(in crate::emitter) fn python_step(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Option<PythonStep> {
        let is_python = |ty: TypeId| matches!(self.mir.types.get(ty), Some(Type::PyValue));
        // A `None` goes into one that may be left out as the value it is.
        let is_declinable = matches!(
            self.mir.types.get(target),
            Some(Type::Optional(_, smelt_hir::Absence::Declined))
        );
        match (is_python(source), is_python(target)) {
            (true, false) if is_declinable => None,
            (true, false) if self.erased_reason(target, scope).is_some() => {
                Some(PythonStep::Cross(PythonCrossing::IntoErased))
            }
            (true, false) => Some(PythonStep::Read),
            (false, true) if self.erased_reason(source, scope).is_some() => {
                Some(PythonStep::Cross(PythonCrossing::FromErased))
            }
            (false, true) => Some(PythonStep::Store),
            _ => None,
        }
    }

    /// Write `step`, which is [`Self::python_step`] of `source` and `target`.
    pub(in crate::emitter) fn write_python_step(
        &self,
        step: PythonStep,
        value_text: &RustExpr,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        match step {
            PythonStep::Cross(crossing) => {
                let _reason = self.open_python_crossing(source, target, scope);
                self.python_value_crossing(value_text, crossing)
            }
            // `T | None` where `T` is `Any`: the one `None` is the optional's
            // own.
            PythonStep::Read => Ok(self
                .python_value_read_text(value_text, source, target)?
                .postfix(".unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))")),
            PythonStep::Store => Ok(Self::into_python_value(value_text)),
        }
    }

    /// How Python compares two values of which one has no static type, or of
    /// which one is or holds a type parameter; `None` for any other pair.
    pub(in crate::emitter) fn python_value_rule(
        &self,
        op: BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<PythonValueEquality>, EmitError> {
        let (left, right) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        let is_absent = |operand: &Operand, ty| {
            self.is_bare_absent(ty)
                || matches!(
                    operand,
                    Operand::Const(Constant::None | Constant::Undefined | Constant::Declined)
                )
        };
        let has_absent = is_absent(lhs, left) || is_absent(rhs, right);
        if has_absent && matches!(op, BinOp::JsStrictEq | BinOp::JsStrictNotEq) {
            let asked = if is_absent(rhs, right) { left } else { right };
            match self.mir.types.get(asked) {
                Some(Type::PyValue) => return Ok(Some(PythonValueEquality::IsNone)),
                // The optional itself says whether the value is there.
                Some(Type::Optional(present, _)) if self.is_never_none(*present) => {
                    return Ok(None);
                }
                _ => {}
            }
        }
        let of_argument = !has_absent
            && (self.asks_argument_equality(left) || self.asks_argument_equality(right));
        let is_contents = matches!(op, BinOp::Eq | BinOp::NotEq);
        if of_argument && left == right && is_contents {
            return Ok(Some(PythonValueEquality::Argument));
        }
        let is_python = matches!(self.mir.types.get(left), Some(Type::PyValue));
        let is_mixed = left != right
            && (self.holds_python_value(left)
                || self.holds_python_value(right)
                || (self.function.language == Language::Python
                    && instantiates_one_class_twice(self.mir, left, right)));
        // Two `int`s that may hold members of an `Enum` are told apart as objects.
        let is_member = matches!(op, BinOp::JsStrictEq | BinOp::JsStrictNotEq)
            && [left, right]
                .iter()
                .all(|ty| self.mir.types.get(*ty) == Some(&Type::PyInt))
            && self.context.demand().has(Need::IntMembers);
        Ok(if !is_python && !is_mixed && !of_argument && !is_member {
            None
        } else if is_contents {
            Some(PythonValueEquality::Contents)
        } else if matches!(op, BinOp::JsStrictEq | BinOp::JsStrictNotEq) {
            Some(PythonValueEquality::Identity)
        } else {
            None
        })
    }

    /// Whether no value of type `ty` is Python's `None`.
    fn is_never_none(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(
                Type::Bool
                    | Type::PyInt
                    | Type::Float
                    | Type::PyStr
                    | Type::List(_)
                    | Type::Dict(_, _)
                    | Type::Set(_)
                    | Type::Tuple(_)
                    | Type::Class { .. }
            )
        )
    }

    /// Writes the equality `rule` decides, or its negation.
    pub(in crate::emitter) fn write_python_value(
        &self,
        rule: PythonValueEquality,
        lhs: &Operand,
        rhs: &Operand,
        negated: bool,
    ) -> Result<RustExpr, EmitError> {
        let (method, left, right) = match rule {
            PythonValueEquality::Argument => (
                if self.context.demand().has(Need::PyEqualParams) {
                    "eq"
                } else {
                    "smelt_eq"
                },
                self.operand_borrow_expr(lhs)?,
                self.operand_borrow_expr(rhs)?,
            ),
            PythonValueEquality::Contents => (
                "py_eq",
                self.python_operand(lhs)?,
                self.python_operand(rhs)?,
            ),
            PythonValueEquality::Identity => (
                "is_same",
                self.python_operand(lhs)?,
                self.python_operand(rhs)?,
            ),
            PythonValueEquality::IsNone => {
                let is_left = matches!(
                    self.mir.types.get(self.operand_ty(lhs)?),
                    Some(Type::PyValue)
                );
                let asked = self.operand_borrow_expr(if is_left { lhs } else { rhs })?;
                let test = format!("matches!({}, SmeltPyValue::None)", asked.delimited());
                return Ok(if negated {
                    RustExpr::loose(format!("!{test}"))
                } else {
                    RustExpr::atom(test)
                });
            }
        };
        let equal = left.postfix(format!(".{method}({})", right.looked_at().delimited()));
        let asks_builtin = matches!(rule, PythonValueEquality::Contents)
            && self.context.demand().has(Need::PyBuiltinUnequal);
        if negated && asks_builtin {
            return Ok(left.postfix(format!(".py_ne({})", right.looked_at().delimited())));
        }
        Ok(if negated {
            RustExpr::loose(format!("!{}", equal.tight()))
        } else {
            equal
        })
    }

    /// Whether two values of type `ty` are compared by their type argument: `ty` is or
    /// holds a type parameter this Python body spells as a Rust generic, whose bound is
    /// `PartialEq`, or `SmeltPyTyped` (`smelt_eq`) where that does not say it all
    /// ([`crate::param_bounds`]).
    pub(in crate::emitter) fn asks_argument_equality(&self, ty: TypeId) -> bool {
        self.function.language == Language::Python
            && (self.context.demand().has(Need::PyTypedParams)
                || self.context.demand().has(Need::PyEqualParams))
            && self.holds_lifted_type_param(ty)
    }

    /// `operand` as the Python value of no static type it is or holds.
    pub(in crate::emitter) fn python_operand(
        &self,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(operand)?;
        if matches!(self.mir.types.get(ty), Some(Type::PyValue)) {
            return self.operand_borrow_expr(operand);
        }
        self.value_at_type(operand, self.type_id(Type::PyValue)?)
    }

    /// `isinstance(value, targets)` of a Python value of no static type
    /// (`Rvalue::PyValueInstance`), or of a type parameter, whose type argument
    /// answers it (`SmeltPyTyped::is_builtin`) without converting the value. A
    /// method call, since a closure may hold the value by reference.
    pub(in crate::emitter) fn python_value_instance(
        &self,
        value: &Operand,
        targets: &[PyInstanceTarget],
    ) -> Result<RustExpr, EmitError> {
        let value_text = self.operand_borrow_expr(value)?;
        let mut tests = Vec::new();
        for target in targets {
            let builtin = match target {
                PyInstanceTarget::Int => "Int",
                PyInstanceTarget::Float => "Float",
                PyInstanceTarget::Str => "Str",
                PyInstanceTarget::Bool => "Bool",
                PyInstanceTarget::List => "List",
                PyInstanceTarget::Dict => "Dict",
                PyInstanceTarget::Set => "Set",
                PyInstanceTarget::FrozenSet => "FrozenSet",
                PyInstanceTarget::Tuple => "Tuple",
                PyInstanceTarget::Range => "Range",
                PyInstanceTarget::Class(_) => "",
            };
            let (method, argument) = if let PyInstanceTarget::Class(class) = target {
                ("is_instance", self.py_class_tags_literal(&[*class]))
            } else {
                ("is_builtin", format!("SmeltPyBuiltin::{builtin}"))
            };
            tests.push(
                value_text
                    .postfix(format!(".{method}({argument})"))
                    .tight()
                    .to_string(),
            );
        }
        Ok(if let [only] = tests.as_slice() {
            RustExpr::chain(only.clone())
        } else {
            RustExpr::loose(tests.join(" || "))
        })
    }

    /// Renders a raising operator on a Python value of no static type
    /// (`Rvalue::PyValueCall`).
    pub(in crate::emitter) fn python_value_call(
        &self,
        op: PyValueOp,
        left: &Operand,
        right: &Operand,
        dest_ty: Option<TypeId>,
    ) -> Result<RenderedCall, EmitError> {
        let (function, operator) = match op {
            PyValueOp::Arithmetic(arithmetic) => (
                "smelt_py_arithmetic",
                format!("SmeltPyArithmetic::{arithmetic:?}"),
            ),
            PyValueOp::InPlace(arithmetic) => (
                "smelt_py_arithmetic_in_place",
                format!("SmeltPyArithmetic::{arithmetic:?}"),
            ),
            PyValueOp::Lt | PyValueOp::Lte | PyValueOp::Gt | PyValueOp::Gte => {
                ("smelt_py_order", format!("SmeltPyOrder::{op:?}"))
            }
        };
        let result = dest_ty.is_some_and(|ty| self.is_lifted_type_param(ty));
        if (op.is_ordering() || result) && self.are_of_one_type_param(left, right)? {
            // The type argument answers for its own values.
            let method = function.replace("_py_", "_");
            return Ok(RenderedCall::propagating(RustExpr::chain(format!(
                "SmeltPyTyped::{method}({}, {operator}, {})",
                self.operand_borrow_expr(left)?.looked_at().delimited(),
                self.operand_borrow_expr(right)?.looked_at().delimited()
            ))));
        }
        Ok(RenderedCall::propagating(RustExpr::chain(format!(
            "{function}({operator}, {}, {})",
            self.python_operand(left)?.looked_at().delimited(),
            self.python_operand(right)?.looked_at().delimited()
        ))))
    }

    /// Whether `left` and `right` are values of one type parameter.
    fn are_of_one_type_param(&self, left: &Operand, right: &Operand) -> Result<bool, EmitError> {
        let (left_ty, right_ty) = (self.operand_ty(left)?, self.operand_ty(right)?);
        Ok(left_ty == right_ty && self.is_lifted_type_param(left_ty))
    }

    /// Renders the call that `opening` opens, whose last argument is the dynamic `value`.
    fn python_opened_call(
        &self,
        opening: &str,
        value: &Operand,
    ) -> Result<RenderedCall, EmitError> {
        let operand = self.python_operand(value)?;
        Ok(RenderedCall::propagating(RustExpr::chain(format!(
            "{opening}{})",
            operand.looked_at().delimited()
        ))))
    }

    /// Renders `len(value)`, `abs(value)`, a conversion or a unary operator of a value that a type parameter or
    /// a dynamic slot holds (`Rvalue::PyValueMeasured`).
    pub(in crate::emitter) fn python_measure_call(
        &self,
        measure: PyValueMeasure,
        value: &Operand,
    ) -> Result<RenderedCall, EmitError> {
        let (method, function) = match measure {
            PyValueMeasure::Len => ("smelt_len", "smelt_py_len"),
            PyValueMeasure::Abs => ("smelt_abs", "smelt_py_abs"),
            PyValueMeasure::Int => return self.python_opened_call("smelt_py_to_int(", value),
            PyValueMeasure::Float => return self.python_opened_call("smelt_py_to_float(", value),
            PyValueMeasure::Neg | PyValueMeasure::Pos | PyValueMeasure::Invert => {
                let function = format!("smelt_py_unary(SmeltPyMeasure::{measure:?}, ");
                return self.python_opened_call(&function, value);
            }
        };
        let call = if self.is_lifted_type_param(self.operand_ty(value)?) {
            format!(
                "SmeltPyTyped::{method}({})",
                self.operand_borrow_expr(value)?.looked_at().delimited()
            )
        } else {
            format!(
                "{function}({})",
                self.python_operand(value)?.looked_at().delimited()
            )
        };
        Ok(RenderedCall::propagating(RustExpr::chain(call)))
    }

    /// Renders Python's `a, b = items` of a list or a generator
    /// (`Rvalue::PythonUnpack`).
    pub(in crate::emitter) fn python_unpack(
        &self,
        items: &Operand,
        count: usize,
        counted: bool,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let held = self.operand_borrow_expr(items)?;
        let (call, item) = match self.mir.types.get(self.operand_ty(items)?) {
            Some(Type::List(item)) => (
                format!(
                    "smelt_py_unpack(&{}, {counted})",
                    held.postfix(".borrow()").tight()
                ),
                *item,
            ),
            Some(Type::Generator { yield_ty, .. }) => (
                format!("smelt_py_unpack_steps(&{})", held.tight()),
                *yield_ty,
            ),
            _ => return Err(EmitError::new("only a list or a generator is unpacked")),
        };
        self.unpacked(&call, item, count)
    }

    /// Renders Python's `a, b = value` of a value of no static type
    /// (`Rvalue::PyValueUnpack`).
    pub(in crate::emitter) fn python_value_unpack(
        &self,
        value: &Operand,
        count: usize,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let call = format!(
            "smelt_py_unpack_value(&{})",
            self.python_operand(value)?.tight()
        );
        self.unpacked(&call, self.type_id(Type::PyValue)?, count)
    }

    /// The tuple of the `count` items that `call` answers as an array.
    fn unpacked(
        &self,
        call: &str,
        item: TypeId,
        count: usize,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let ty = self.type_id(Type::Tuple(vec![item; count]))?;
        let names = (0..count)
            .map(|index| format!("smelt_item{index}"))
            .collect::<Vec<_>>()
            .join(", ");
        let one = if count == 1 { "," } else { "" };
        let array = format!("{call}.map(|[{names}]| ({names}{one}))");
        Ok((RenderedCall::propagating(RustExpr::chain(array)), ty))
    }

    /// Renders a method call on a value of no static type
    /// (`Rvalue::PyValueMethod`).
    pub(in crate::emitter) fn python_method_call(
        &self,
        receiver: &Operand,
        method: &str,
        names: &[String],
        args: &[Operand],
    ) -> Result<RenderedCall, EmitError> {
        let values = args
            .iter()
            .map(|arg| {
                Ok(self
                    .value_at_type(arg, self.type_id(Type::PyValue)?)?
                    .into_string())
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        let given = names
            .iter()
            .map(|name| format!("{name:?}"))
            .collect::<Vec<_>>();
        Ok(RenderedCall::propagating(RustExpr::chain(format!(
            "smelt_py_call_method(&{}, {method:?}, &[{}], &[{}])",
            self.python_operand(receiver)?.tight(),
            values.join(", "),
            given.join(", ")
        ))))
    }

    /// A typed value stored as a Python value of no static type.
    pub(in crate::emitter) fn into_python_value(value_text: &RustExpr) -> RustExpr {
        Self::owned_python_value(&value_text.cloned_value())
    }

    /// An owned typed value, a literal for one, stored as a Python value of no
    /// static type.
    pub(in crate::emitter) fn owned_python_value(value_text: &RustExpr) -> RustExpr {
        RustExpr::chain(format!(
            "{PYTHON_VALUE_STORE_FN}({})",
            value_text.delimited()
        ))
    }

    /// `type(value).__name__` of a dynamic value, or of a type parameter's; its
    /// `__qualname__` when `qualified`.
    pub(in crate::emitter) fn python_type_name(
        &self,
        value: &Operand,
        qualified: bool,
    ) -> Result<RustExpr, EmitError> {
        let named = self.python_operand(value)?;
        Ok(if qualified {
            let text = named.tight();
            RustExpr::atom(format!(
                "smelt_py_qualified_name({text}.class_names(), {text}.type_name()).to_owned()"
            ))
        } else {
            named.postfix(".type_name().to_owned()")
        })
    }

    /// Whether a value of type `ty` crosses an erased type parameter as a
    /// Python value: the program asks such values what class they are, and the
    /// JavaScript value of this one would not say
    /// ([`Self::loses_python_kind`]).
    pub(in crate::emitter) fn keeps_python_kind(&self, ty: TypeId) -> bool {
        self.context.demand().has(Need::PyTypedParams)
            && match self.context.python_crossing.get() {
                PythonCrossingState::Because(ErasureReason::ErasedGeneric) => {
                    self.loses_python_kind(ty)
                }
                PythonCrossingState::Adapter => {
                    matches!(self.mir.types.get(ty), Some(Type::PyInt))
                }
                PythonCrossingState::Because(_)
                | PythonCrossingState::Operation
                | PythonCrossingState::Unexplained => false,
            }
    }

    /// Whether `ty` is a container an erased type parameter carries as a
    /// Python value ([`Self::keeps_python_kind`]). Its extraction is written
    /// out in place; every other type's impl takes the carried value back.
    pub(in crate::emitter) fn carries_python_container(&self, ty: TypeId) -> bool {
        self.keeps_python_kind(ty)
            && !matches!(
                self.mir.types.get(ty),
                Some(Type::PyInt | Type::Union(_) | Type::Class { .. })
            )
    }

    /// A value an erased type parameter carried, read back at `target`: the
    /// Python value that went in, or what `convert` makes of one that came as a
    /// JavaScript value. The carried value is read once, under a name.
    pub(in crate::emitter) fn carried_python_value(
        &self,
        value_text: &RustExpr,
        target: TypeId,
        convert: impl FnOnce(&RustExpr) -> Result<RustExpr, EmitError>,
    ) -> Result<RustExpr, EmitError> {
        let converted = convert(&RustExpr::path("smelt_carried"))?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_carried = {}; match {PYTHON_TESTED_READ_FN}::<_, {}>(&smelt_carried) {{ Ok(smelt_value) => smelt_value, Err(_) => {} }} }}",
            value_text.cloned_value().delimited(),
            self.rendered_type(target)?,
            converted.delimited(),
        )))
    }

    /// Whether `ty` is a type parameter, or an optional of one.
    fn is_type_param_value(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { .. }) => true,
            Some(Type::Optional(inner, _)) => self.is_type_param_value(*inner),
            _ => false,
        }
    }

    /// Renders a value of a type parameter at the builtin type that bounds it,
    /// which it is one of (`Rvalue::PyValueRead` that cannot fail).
    pub(in crate::emitter) fn python_bound_read_text(
        &self,
        value: &Operand,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let value_text = self.operand_borrow_expr(value)?;
        let source = self.operand_ty(value)?;
        if !self.is_type_param_value(source) {
            let read = self.python_value_read_text(&value_text, source, target)?;
            return Ok(RustExpr::chain(format!(
                "{}.unwrap_or_else(|error| smelt_panic_throw(error))",
                read.tight()
            )));
        }
        Ok(RustExpr::chain(format!(
            "smelt_py_bound_read::<{}, {}>({})",
            self.rendered_type(source)?,
            self.rendered_type(target)?,
            value_text.looked_at().delimited()
        )))
    }

    /// The checked read of `value_text` at `target`: a `Result` whose error is
    /// the raised `TypeError`.
    pub(in crate::emitter) fn python_value_read_text(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let target_text = self.rendered_type(target)?;
        if self.is_type_param_value(source) {
            // Naming the source type takes a value held by reference too.
            let source_text = self.rendered_type(source)?;
            return Ok(RustExpr::chain(format!(
                "{PYTHON_TESTED_READ_FN}::<{source_text}, {target_text}>({})",
                value_text.looked_at().delimited()
            )));
        }
        let value = if matches!(self.mir.types.get(source), Some(Type::PyValue)) {
            value_text.clone()
        } else {
            Self::into_python_value(value_text)
        };
        Ok(RustExpr::chain(format!(
            "{PYTHON_VALUE_READ_FN}::<{target_text}>({})",
            value.looked_at().delimited()
        )))
    }
}

/// The `impl SmeltPyTyped` of a class: how an instance goes into a slot of no
/// static type, and comes back out.
///
/// An instance is stored at its own runtime class, whichever class the slot it
/// came from declares, so its text is its own class's. It is read back as that
/// class or as any class above it.
#[expect(
    clippy::too_many_arguments,
    reason = "one class impl and its rendering context"
)]
pub(crate) fn python_typed_class_impl_text(
    mir: &Mir,
    context: &EmitContext,
    class: &smelt_mir::MirClass,
    class_name: &str,
    impl_generics: &str,
    type_args: &str,
    function: &MirFunction,
) -> Result<String, EmitError> {
    let emitter = FunctionEmitter::for_generated_item(
        mir,
        context,
        function,
        class.type_params.iter().map(|param| param.name).collect(),
    )?;
    let source_name = crate::class_identity::python_class_name(mir, class.name);
    let own_type = format!("{class_name}{type_args}");
    let (mut upward, mut downward) = (String::new(), String::new());
    if context.is_polymorphic_class(class.name) {
        for concrete in crate::class_polymorphism::concrete_classes(
            mir,
            context.polymorphic_classes(),
            class.name,
        ) {
            if concrete == class.name {
                continue;
            }
            let upcast = crate::class_polymorphism::upcast_handle_expr(
                mir,
                context,
                concrete,
                class.name,
                &RustExpr::path("smelt_value"),
            )?;
            for DescendantHandle {
                name, args, is_own, ..
            } in descendant_handles(mir, context, class, concrete)?
            {
                upward.push_str(&format!(
                    "        let smelt_any = match smelt_any.downcast::<{record_cell}>() {{ Ok(smelt_cell) => return SmeltPyTyped::into_py_value({name}(smelt_cell)), Err(smelt_other) => smelt_other }};\n", record_cell = crate::record_cell::cell_type(&name, &args)));
                let found = format!("value.stored_as::<{name}{args}>()");
                downward.push_str(&if is_own {
                    format!(".or_else(|| {found}.map(|smelt_value| {upcast}))")
                } else {
                    format!(".or_else(|| {found}.and_then(|smelt_value| (&{upcast} as &dyn ::std::any::Any).downcast_ref::<Self>().cloned()))")
                });
            }
        }
        upward = format!(
            "        let smelt_any = self.0.clone().smelt_any();\n{upward}        let _ = smelt_any;\n"
        );
    } else if let Some(own) = crate::classes::class_self_type(mir, class.name)
        && !context.is_reference_class(class.name)
        && class.type_params.is_empty()
    {
        for (below, held) in crate::class_upcasts::plain_values_below(mir, class.name) {
            let at_class = super::bound_dispatch::at_the_bound(
                mir,
                context,
                below,
                own,
                ("smelt_value", false),
            )?;
            downward.push_str(&format!(
                ".or_else(|| value.stored_as::<{}>().map(|smelt_value| {{ {at_class} }}))",
                emitter.rendered_type(held)?
            ));
        }
    }
    if exception_base(class).is_some() {
        downward.push_str(&format!(
            ".or_else(|| value.stored_as::<SmeltPyException>()?.instance_if({}))",
            emitter.py_exception_downcast(class.name)?
        ));
    }
    if let Some(dictionary) = super::python_typed_dict::TypedDictGlue::of(class) {
        return dictionary.impl_text(
            (mir, context),
            (&own_type, impl_generics),
            (source_name, context.is_reference_class(class.name)),
            (&upward, &downward),
        );
    }
    let default_repr = format!("|_| \"<__main__.{source_name} object>\".to_owned()");
    let has_repr = super::py_text_protocol::class_has_python_repr(mir, context, class.name);
    let str_method = class.protocols.iter().find_map(|protocol| match protocol {
        MirClassProtocol::Str { method } => mir.functions.get(usize::try_from(method.0).ok()?),
        MirClassProtocol::Repr { .. }
        | MirClassProtocol::Eq { .. }
        | MirClassProtocol::Hash { .. }
        | MirClassProtocol::ObjectRepr { .. }
        | MirClassProtocol::PyEnum { .. }
        | MirClassProtocol::PyNamedTuple
        | MirClassProtocol::PyTypedDict { .. }
        | MirClassProtocol::PyException { .. } => None,
    });
    let repr = if has_repr {
        "SmeltPyRepr::py_repr".to_owned()
    } else {
        default_repr.clone()
    };
    let text = match str_method {
        _ if has_repr => "SmeltPyRepr::py_str".to_owned(),
        Some(method) => format!(
            "|smelt_value| {}",
            super::py_text_protocol::text_method_call(mir, context, method, "smelt_value")?
        ),
        None => default_repr,
    };
    let identity = if context.is_reference_class(class.name) {
        "|value| Some(::std::rc::Rc::as_ptr(&value.0).cast::<()>().addr())"
    } else {
        "|_| None"
    };
    let mut fields = format!(", classes: {}", class_names_text(&emitter, mir, class));
    let typed_operators = if context.demand().has(Need::PyValueOps) {
        let operators = super::python_operators::ClassOperators::of(mir, context, class)?;
        fields.push_str(&operators.dynamic_fields());
        operators.typed_methods()
    } else {
        String::new()
    };
    if context.demand().has(Need::Unknown) {
        fields.push_str(", js: |value| value.clone().into_smelt_unknown()");
    }
    if context.demand().has(Need::PyValueMethods) {
        fields.push_str(&format!(
            ", methods: {}",
            super::python_methods::dynamic_methods(mir, context, class, source_name)?
        ));
    }
    // An instance of a class with subclasses answers with its own class.
    let class_names = if context.is_polymorphic_class(class.name) {
        "SmeltPyTyped::class_names(&self.clone().into_py_value())".to_owned()
    } else {
        class_names_text(&emitter, mir, class)
    };
    if context.demand().has(Need::PyIntEnum) {
        let also = crate::int_enums::value_text(mir, context, class, "smelt_value").map_or_else(
            || "|_| None".to_owned(),
            |found| format!("|smelt_value| Some(SmeltPyTyped::into_py_value({found}.clone()))"),
        );
        fields.push_str(&format!(", also: {also}"));
    }
    if context.demand().has(Need::PyNamedTuple) {
        let items = crate::dataclass_equality::named_tuple_of(mir, class.name).map_or_else(
            || "|_| None".to_owned(),
            |tuple| {
                format!(
                    "|smelt_value| Some({})",
                    field_values_text(mir, context, class, &tuple.fields)
                )
            },
        );
        fields.push_str(&format!(", items: {items}"));
    }
    if context.demand().has(Need::PyObjectEq) {
        fields.push_str(&format!(
            ", asks: {}",
            crate::dataclass_equality::object_equality(mir, context, class.name, &own_type)?
        ));
    }
    if context.demand().has(Need::PyObjectHash) {
        fields.push_str(&format!(
            ", hashed: {}",
            crate::class_keys::dynamic_hash(mir, context, class)?
        ));
    }
    let from_key = named_tuple_key_text(class)
        .unwrap_or_else(|| crate::int_enums::key_text(mir, context, class));
    let equality = generic_equality_text(&emitter, class)?;
    if context.demand().has(Need::PyTypedParams) {
        fields.push_str(&format!(
            ", fields: {}",
            if equality.is_empty() {
                "None".to_owned()
            } else {
                compared_fields_text(mir, context, class)
            }
        ));
    }
    let same = if equality.is_empty() {
        crate::dataclass_equality::same_value(mir, context, class)
    } else {
        "SmeltPyTyped::smelt_eq".to_owned()
    };
    Ok(format!(
        "\nimpl{impl_generics} SmeltPyTyped for {own_type} {{\n    fn py_type_name() -> &'static str {{ {source_name:?} }}\n    fn class_names(&self) -> &'static [&'static str] {{ {class_names} }}\n    fn into_py_value(self) -> SmeltPyValue {{\n{upward}        SmeltPyValue::Object(::std::rc::Rc::new(SmeltPyInstance {{ value: self, name: {source_name:?}, repr: {repr}, text: {text}, same: {same}, identity: {identity}{fields} }}))\n    }}\n    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {{ value.stored_as::<Self>(){downward} }}\n{from_key}{equality}{typed_operators}}}\n"
    ))
}

/// `SmeltPyTyped::smelt_eq` of a generic class whose instances compare by
/// their fields, or nothing for a class whose own `==` answers.
///
/// Its `PartialEq` asks one of each type argument, which a body holding the
/// class at its own type parameter does not have.
fn generic_equality_text(
    emitter: &FunctionEmitter<'_>,
    class: &smelt_mir::MirClass,
) -> Result<String, EmitError> {
    let (mir, context) = (emitter.mir, emitter.context);
    if class.type_params.is_empty() {
        return Ok(String::new());
    }
    let fields = crate::classes::effective_class_fields(mir, class);
    let compare = |field: &smelt_mir::MirField, (left, right): (&str, &str)| {
        if emitter.holds_type_param(field.ty) {
            Ok(format!("SmeltPyTyped::smelt_eq(&{left}, &{right})"))
        } else {
            crate::dataclass_equality::field_equality(mir, context, field, (left, right))
        }
    };
    let body = if context.is_reference_class(class.name) {
        crate::dataclass_equality::contents_equality(mir, context, class.name, &compare)?
    } else {
        let compared = fields
            .iter()
            .map(|field| {
                let name = context.names().field_text(mir, field.name);
                compare(
                    field,
                    (
                        &format!("smelt_left.{name}"),
                        &format!("smelt_right.{name}"),
                    ),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let answer = if compared.is_empty() {
            "true".to_owned()
        } else {
            compared.join(" && ")
        };
        Some(format!(
            "let (smelt_left, smelt_right) = (self, other); {answer}"
        ))
    };
    Ok(body.map_or_else(String::new, |text| {
        format!("    fn smelt_eq(&self, other: &Self) -> bool {{ {text} }}\n")
    }))
}

/// The function answering the fields `==` compares of a generic dataclass, as
/// Python values.
fn compared_fields_text(mir: &Mir, context: &EmitContext, class: &smelt_mir::MirClass) -> String {
    let fields = crate::dataclass_equality::compared_fields(mir, class.name)
        .unwrap_or_else(|| crate::classes::effective_class_fields(mir, class));
    let values = field_values_text(mir, context, class, &fields);
    format!("Some(|smelt_value| {values})")
}

/// `SmeltPyTyped::from_py_key` of a named tuple: the tuple of its fields finds
/// it among the members of a set. `None` for any other class.
fn named_tuple_key_text(class: &smelt_mir::MirClass) -> Option<String> {
    let mut protocols = class.protocols.iter();
    if !protocols.any(|protocol| matches!(protocol, MirClassProtocol::PyNamedTuple)) {
        return None;
    }
    let count = class.fields.len();
    let read = "SmeltPyTyped::from_py_key(smelt_items.next()?)?";
    let fields = vec![read; count].join(", ");
    Some(format!(
        "    fn from_py_key(value: &SmeltPyValue) -> Option<Self> {{\n        value.stored_as::<Self>().or_else(|| match value.parts()? {{ SmeltPyParts::Tuple(smelt_items) if smelt_items.len() == {count} => {{ let mut smelt_items = smelt_items.iter(); Some(Self::new({fields})) }}, _ => None }})\n    }}\n"
    ))
}

/// The values of `fields` of `smelt_value`, an instance of `class`, each at its
/// dynamic value.
fn field_values_text(
    mir: &Mir,
    context: &EmitContext,
    class: &smelt_mir::MirClass,
    fields: &[smelt_mir::MirField],
) -> String {
    let cell = if context.is_reference_class(class.name) {
        crate::record_cell::hold(context, class.name, "smelt_value.0", "smelt_held")
    } else {
        "let smelt_held = smelt_value; ".to_owned()
    };
    let values = fields
        .iter()
        .map(|field| {
            let place = crate::record_cell::held_place(
                mir,
                context,
                class.name,
                ("smelt_value.0", "smelt_held"),
                field.name,
            );
            format!("{place}.clone().into_py_value()")
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("{{ {cell}vec![{values}] }}")
}

/// `class` and every program class above it, itself first.
fn class_and_bases(mir: &Mir, class: &smelt_mir::MirClass) -> Vec<Symbol> {
    let mut names = Vec::new();
    let mut pending = std::collections::VecDeque::from([class.name]);
    while let Some(name) = pending.pop_front() {
        if names.contains(&name) {
            continue;
        }
        names.push(name);
        if let Some(found) = mir.classes.iter().find(|candidate| candidate.name == name) {
            pending.extend(found.program_bases());
        }
    }
    names
}

/// The names of `class` and every class above it, the builtin ones of an
/// exception among them.
fn class_names_text(
    emitter: &FunctionEmitter<'_>,
    mir: &Mir,
    class: &smelt_mir::MirClass,
) -> String {
    let own = emitter.py_class_tags_literal(&class_and_bases(mir, class));
    let chain = exception_base(class)
        .and_then(|builtin| mir.symbols.get(builtin))
        .and_then(smelt_stdlib::py_exceptions::builtin_exception_chain)
        .unwrap_or_default();
    let names = chain.iter().map(|name| format!(", {name:?}"));
    format!(
        "{}{}]",
        own.trim_end_matches(']'),
        names.collect::<String>()
    )
}

/// The builtin class above `class`, an exception of the program.
fn exception_base(class: &smelt_mir::MirClass) -> Option<Symbol> {
    class.protocols.iter().find_map(|protocol| match protocol {
        MirClassProtocol::PyException { builtin_base, .. } => Some(*builtin_base),
        MirClassProtocol::Str { .. }
        | MirClassProtocol::Repr { .. }
        | MirClassProtocol::Eq { .. }
        | MirClassProtocol::Hash { .. }
        | MirClassProtocol::ObjectRepr { .. }
        | MirClassProtocol::PyEnum { .. }
        | MirClassProtocol::PyNamedTuple
        | MirClassProtocol::PyTypedDict { .. } => None,
    })
}

/// The first lines of a type's conversion from the erased runtime in a program
/// with Python values of no static type: a value carried as one is taken back
/// as it is where it has this type, and is read as its JavaScript value where
/// it has another.
pub(crate) fn takes_back_carried_text(demand: &RuntimeDemand) -> &'static str {
    if demand.has(Need::PyValue) {
        "let value = match smelt_py_carried::<Self>(value) { Ok(smelt_carried) => return smelt_carried, Err(smelt_other) => smelt_other };"
    } else {
        ""
    }
}

/// [`takes_back_carried_text`] of a union, which is carried as its live member.
/// A generic one has no `SmeltPyTyped` where it is converted.
pub(super) fn union_takes_back_carried_text(demand: &RuntimeDemand, generic: bool) -> &'static str {
    if generic || !demand.has(Need::PyValue) {
        takes_back_carried_text(demand)
    } else {
        "if let SmeltUnknown::Python(smelt_carried) = &value { if let Some(smelt_value) = SmeltPyTyped::from_py_value(smelt_carried) { return smelt_value; } }\n"
    }
}

/// The methods of `SmeltKey` by which a Python union is a set member or a dict
/// key: two values of one arm compare as that arm's type does, and two
/// numbers, or two texts, of different arms by value (`1 == 1.0 == True`, `Level.LOW
/// == 1`, `Color.RED == "red"`).
pub(crate) fn python_union_key_text(
    mir: &Mir,
    context: &EmitContext,
    members: &[TypeId],
) -> String {
    let can_fail = context.demand().has(Need::PyUnhashable);
    let answer = |hash: &str| {
        if can_fail {
            format!("Ok(Some({hash}))")
        } else {
            format!("Some({hash})")
        }
    };
    let of_member = if can_fail { "checked_hash" } else { "key_hash" };
    let data = |member: TypeId| crate::int_enums::member_data(mir, member);
    let arms_with = |wanted: PyEnumData| -> Vec<(usize, TypeId)> {
        let arms = members.iter().copied().enumerate();
        arms.filter(|(_, member)| data(*member) == Some(wanted))
            .collect()
    };
    // The number or text of a value of an arm.
    let value = |member: TypeId, held: &str| {
        crate::int_enums::held_value_text(mir, context, member, held)
            .map_or_else(|| held.to_owned(), |text| format!("(&{text})"))
    };
    let mut same = String::new();
    let mut hash = String::new();
    for (index, member) in members.iter().enumerate() {
        // A function is the object it is. Where unions of functions are keys, the
        // registry says so (`impl SmeltKey for Rc`).
        if matches!(mir.types.get(*member), Some(Type::Function(_)))
            && !context.demand().has(Need::FunctionIdentity)
        {
            same.push_str(&format!(
                "            (Self::M{index}(left), Self::M{index}(right)) => ::std::rc::Rc::ptr_eq(left, right),\n"
            ));
            hash.push_str(&format!(
                "            Self::M{index}(value) => {},\n",
                answer("smelt_js_hash_one(&::std::rc::Rc::as_ptr(value).cast::<()>().addr())")
            ));
            continue;
        }
        // Two members of an `Enum` that is also a type of numbers or texts are one
        // when their values are.
        let one = value(*member, "left");
        let is_value = one != "left";
        let other = if is_value {
            value(*member, "right")
        } else {
            "right".to_owned()
        };
        same.push_str(&format!(
            "            (Self::M{index}(left), Self::M{index}(right)) => {one}.same_key({other}),\n"
        ));
        let beside = data(*member).map(|kind| (kind, arms_with(kind)));
        if let Some((kind, arms)) = beside.filter(|(_, arms)| arms.len() > 1 || is_value) {
            let key = |of: TypeId, held: &str| {
                let read = value(of, held);
                match kind {
                    PyEnumData::Int => format!("{read}.number_key()"),
                    PyEnumData::Str => format!("{read}.as_str()"),
                }
            };
            for (position, other_member) in arms.iter().filter(|(position, _)| *position != index) {
                same.push_str(&format!(
                    "            (Self::M{index}(left), Self::M{position}(right)) => {} == {},\n",
                    key(*member, "left"),
                    key(*other_member, "right")
                ));
            }
            hash.push_str(&format!(
                "            Self::M{index}(value) => {},\n",
                match kind {
                    PyEnumData::Int =>
                        answer(&format!("smelt_js_hash_one(&{})", key(*member, "value"))),
                    PyEnumData::Str => format!("{}.{of_member}()", value(*member, "value")),
                }
            ));
        } else {
            hash.push_str(&format!(
                "            Self::M{index}(value) => value.{of_member}(),\n"
            ));
        }
    }
    if members.len() > 1 {
        same.push_str("            _ => false,\n");
    }
    let hashes = crate::class_keys::hash_methods(context, &format!("match self {{ {hash} }}"));
    format!(
        "    fn same_key(&self, other: &Self) -> bool {{\n        match (self, other) {{\n{same}        }}\n    }}\n{hashes}"
    )
}

/// The `impl SmeltPyTyped` of a union enum: the live member goes into a slot of
/// no static type as itself, and a value is read back as the first member that
/// holds it. `bool` is asked before `int` and `int` before `float`, since each
/// accepts the values of the ones before it. A generic union has the impl
/// where its arguments (`params`) have it.
pub(crate) fn python_typed_union_impl_text(
    mir: &Mir,
    (union, members): (TypeId, &[TypeId]),
    impl_generics: &str,
    target: &str,
    params: &[impl std::fmt::Display],
    has_typed_dicts: bool,
) -> String {
    // Only a number type accepts another member's values.
    let rank = |member: TypeId| match mir.types.get(member) {
        Some(Type::PyInt | Type::Int) => 1_u8,
        Some(Type::Float) => 2,
        _ => 0,
    };
    let mut ordered: Vec<(usize, TypeId)> = members.iter().copied().enumerate().collect();
    ordered.sort_by_key(|(_, member)| rank(*member));
    let mut into = String::new();
    let mut builtin = String::new();
    let mut classes = String::new();
    for (index, member) in members.iter().enumerate() {
        let read = "SmeltPyTyped::into_py_value(value)";
        let given = crate::shared_arms::taken(mir, (union, *member), "value", read);
        into.push_str(&format!("            Self::M{index}(value) => {given},\n"));
        let lent = crate::shared_arms::lent(mir, (union, *member), "value");
        builtin.push_str(&format!(
            "            Self::M{index}(value) => SmeltPyTyped::is_builtin({lent}, builtin),\n"
        ));
        classes.push_str(&format!(
            "            Self::M{index}(value) => SmeltPyTyped::class_names({lent}),\n"
        ));
    }
    let made = |index: usize, member: TypeId| {
        crate::shared_arms::constructor(mir, (union, member), &format!("Self::M{index}"))
    };
    let first_of = |read: &str| {
        ordered
            .iter()
            .map(|(index, member)| {
                format!("SmeltPyTyped::{read}(value).map({})", made(*index, *member))
            })
            .reduce(|first, next| format!("{first}.or_else(|| {next})"))
            .unwrap_or_else(|| "None".to_owned())
    };
    let from = first_of("from_py_value");
    let from_key = first_of("from_py_key");
    // A dictionary that is almost one of the members tells which key it lacks.
    let misread = if has_typed_dicts {
        let reasons = members
            .iter()
            .enumerate()
            .map(|(index, member)| format!("smelt_py_misread_as({}, value)", made(index, *member)))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "    fn misread(value: &SmeltPyValue) -> Box<dyn ::std::error::Error> {{ [{reasons}].into_iter().find(|error| smelt_py_is_key_error(error.as_ref())).unwrap_or_else(|| smelt_py_misfit::<Self>(value)) }}\n"
        )
    } else {
        String::new()
    };
    let bounds: Vec<String> = params
        .iter()
        .map(|param| format!("{param}: SmeltPyTyped"))
        .collect();
    let bounded = if bounds.is_empty() {
        String::new()
    } else {
        format!(" where {}", bounds.join(", "))
    };
    format!(
        "impl{impl_generics} SmeltPyTyped for {target}{bounded} {{\n    fn py_type_name() -> &'static str {{ \"union\" }}\n    fn into_py_value(self) -> SmeltPyValue {{\n        match self {{\n{into}        }}\n    }}\n    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {{ {from} }}\n{misread}    fn from_py_key(value: &SmeltPyValue) -> Option<Self> {{ {from_key} }}\n    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool {{\n        match self {{\n{builtin}        }}\n    }}\n    fn class_names(&self) -> &'static [&'static str] {{\n        match self {{\n{classes}        }}\n    }}\n}}\n"
    )
}

/// Whether the two types are one generic class at two type arguments, whose
/// values are of two Rust types.
pub(crate) fn instantiates_one_class_twice(mir: &Mir, left: TypeId, right: TypeId) -> bool {
    left != right
        && matches!(
            (mir.types.get(left), mir.types.get(right)),
            (Some(Type::Class { name, args }), Some(Type::Class { name: other, .. }))
                if name == other && !args.is_empty() && mir.has_class(*name)
        )
}
