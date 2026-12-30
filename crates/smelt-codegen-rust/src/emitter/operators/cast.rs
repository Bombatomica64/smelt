//! `Number(x)`, `String(x)`, `Boolean(x)`, `int(x)` and their kind.
//!
//! [`Cast`] says how a value of one type becomes the text, the number or the
//! flag asked for; [`FunctionEmitter::write_cast`] writes it.

use smelt_hir::{Absence, PrimitiveCastOp, Type, TypeId};
use smelt_mir::Operand;

use super::super::primitive_cast::string_to_number_call;
use super::super::{AbsentSpelling, FunctionEmitter};
use crate::EmitError;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

/// How a value is converted to the type a cast asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Cast {
    /// It is one already.
    Itself,
    /// The primitive an object answers when asked, with the text of it when
    /// `is_text`, and any other value unchanged.
    Primitive {
        /// The hint the object is asked with.
        hint: &'static str,
        /// Whether the answer is wanted as a string.
        is_text: bool,
    },
    /// `ToBoolean`.
    Truth,
    /// `ToNumber`, or Python's `float`.
    Number(NumberOf),
    /// `Number(x)` of a value that may hold a `bigint`.
    NumberOfAny,
    /// Python's `int`, or a machine integer.
    Integer(IntegerOf),
    /// A Python `int`.
    PythonInteger(PythonIntegerOf),
    /// The low bits, as a machine integer of this Rust type.
    LowBits(&'static str),
    /// The same of an optional number.
    OptionalLowBits,
    /// The `f64` of an optional machine integer.
    OptionalFloat,
    /// `ToString`, or Python's `str`.
    Text(TextOf),
    /// The string of a list of code units or code points.
    Codes {
        /// Whether they are code points.
        is_points: bool,
        /// Whether they are the elements of a typed array.
        is_view: bool,
    },
    /// The number a string starts with.
    ParsedPrefix,
    /// The value erased, for a cast to a type that takes any.
    Erased,
    /// No rule reads a value of this type as the one asked for: a `TypeError`
    /// that names both, where the cast is.
    Unconvertible,
}

/// How a value becomes an `f64`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum NumberOf {
    /// It is one.
    Itself,
    /// A machine integer.
    Integer,
    /// A machine integer of a stated width.
    FixedInteger,
    /// `true` is `1`.
    Flag,
    /// The nearest number to a `BigInt`.
    BigInteger,
    /// JavaScript's reading of a string.
    Text,
    /// Python's `float("..")`, which raises on any other text.
    ParsedText,
    /// The time value of a `Date`.
    Time,
    /// JavaScript's reading of an object's text.
    ObjectText,
    /// An absent value: `null` is `0`, `undefined` is `NaN`.
    Absent(Absence),
    /// An erased value: by its tag.
    Tag {
        /// Whether it is a union, erased for the reading.
        union: Option<TypeId>,
    },
    /// An object of the program that may convert itself.
    Asked,
    /// An optional: its absence, or its present value.
    Optional(Absence, TypeId, Box<Self>),
    /// A union: the number of the arm it holds.
    Arms {
        /// The union.
        union: TypeId,
        /// Each arm, and its reading.
        arms: Vec<(TypeId, Self)>,
    },
}

/// How a value becomes an `i64`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum IntegerOf {
    /// `True` is `1`.
    Flag,
    /// The whole part of a float.
    WholePart,
    /// Python's `int("..")`.
    ParsedText,
    /// The time value of a `Date`.
    Time,
}

/// How a value becomes a Python `int`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum PythonIntegerOf {
    /// The number of a `bool`.
    FlagNumber,
    /// The `bool`, which stays one in the `int`.
    Flag,
    /// The member of an `IntEnum`, which stays one in the `int`.
    Member,
    /// An `int`, whose `bool` becomes its number.
    Plain,
    /// A copy of the `int`.
    Copied,
}

/// How a value becomes a string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum TextOf {
    /// As every string position reads it
    /// ([`FunctionEmitter::string_like_operand_expr`]).
    Any,
    /// `Symbol(<description>)`.
    Symbol,
    /// The date and time of a `Date`.
    Date,
    /// Python's text of a value of this type, `None` for an absent one.
    Python {
        /// The kind of value.
        of: PythonText,
        /// Whether it may be absent.
        is_optional: bool,
    },
}

/// A value whose text Python and Rust or JavaScript spell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum PythonText {
    /// `True` or `False`.
    Flag,
    /// The digits.
    Integer,
    /// `repr(x)`: `12.0`.
    Float,
}

impl PythonText {
    /// The text of `value`.
    fn of(self, value: &RustExpr) -> RustExpr {
        match self {
            Self::Flag => RustExpr::loose(format!(
                "if {} {{ \"True\".to_owned() }} else {{ \"False\".to_owned() }}",
                value.delimited()
            )),
            Self::Integer => value.postfix(".to_string()"),
            Self::Float => RustExpr::chain(format!(
                "{}({})",
                smelt_stdlib::runtime_symbols::number_text::PY_FLOAT_REPR_FN,
                value.delimited()
            )),
        }
    }
}

impl NumberOf {
    /// Whether the value is read at its own type, not from an erased copy of it.
    fn is_typed(&self) -> bool {
        match self {
            Self::Itself
            | Self::Integer
            | Self::FixedInteger
            | Self::Flag
            | Self::BigInteger
            | Self::Text
            | Self::ParsedText
            | Self::Time
            | Self::Absent(_) => true,
            Self::ObjectText | Self::Tag { .. } | Self::Asked => false,
            Self::Optional(_, _, present) => present.is_typed(),
            Self::Arms { arms, .. } => arms.iter().all(|(_, arm)| arm.is_typed()),
        }
    }
}

impl FunctionEmitter<'_> {
    /// Whether the cast `op` of `operand` to `dest_ty` reads the value at its own
    /// type, not from an erased copy of it.
    ///
    /// # Errors
    /// When a type is not in the program.
    pub(in crate::emitter) fn cast_is_typed(
        &self,
        op: PrimitiveCastOp,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<bool, EmitError> {
        Ok(match self.cast(op, operand, dest_ty)? {
            Cast::Truth => self.truth(self.operand_ty(operand)?)?.is_typed(),
            Cast::Number(rule) => rule.is_typed(),
            Cast::NumberOfAny => false,
            Cast::Integer(_) | Cast::Text(TextOf::Date) => true,
            Cast::Itself
            | Cast::Primitive { .. }
            | Cast::PythonInteger(_)
            | Cast::LowBits(_)
            | Cast::OptionalLowBits
            | Cast::OptionalFloat
            | Cast::Text(TextOf::Any | TextOf::Symbol | TextOf::Python { .. })
            | Cast::Codes { .. }
            | Cast::ParsedPrefix
            | Cast::Erased
            | Cast::Unconvertible => false,
        })
    }

    /// How the cast `op` of `operand` to `dest_ty` is made.
    ///
    /// # Errors
    /// When a type is not in the program.
    pub(in crate::emitter) fn cast(
        &self,
        op: PrimitiveCastOp,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<Cast, EmitError> {
        let ty = self.mir.types.stored(self.operand_ty(operand)?);
        let Some(dest) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new("cast to a type that is unknown"));
        };
        let is_text = matches!(dest, Type::String | Type::PyStr);
        let decided = match op {
            PrimitiveCastOp::ToPrimitive | PrimitiveCastOp::ToNumericPrimitive => {
                Some(Cast::Primitive {
                    hint: if op == PrimitiveCastOp::ToPrimitive {
                        "default"
                    } else {
                        "number"
                    },
                    is_text: *dest == Type::String,
                })
            }
            PrimitiveCastOp::ToBool => (*dest == Type::Bool).then_some(Cast::Truth),
            PrimitiveCastOp::NumberOfAny
                if *dest == Type::Float
                    && self.context.needs_bigint()
                    && self.may_be_untyped_bigint(ty) =>
            {
                Some(Cast::NumberOfAny)
            }
            PrimitiveCastOp::ToJsNumber | PrimitiveCastOp::NumberOfAny if *dest == Type::Float => {
                self.js_number(ty)?.map(Cast::Number)
            }
            PrimitiveCastOp::ToFloat if *dest == Type::Float => {
                self.float_of(ty)?.map(Cast::Number)
            }
            PrimitiveCastOp::ToFloat => {
                self.optional_machine_cast(ty, dest_ty, Cast::OptionalFloat)
            }
            PrimitiveCastOp::ToInt32 => match (dest, self.mir.types.get(ty)) {
                (Type::FixedInt(width), Some(Type::Float | Type::FixedInt(_))) => {
                    Some(Cast::LowBits(width.rust_name()))
                }
                _ => self.optional_machine_cast(ty, dest_ty, Cast::OptionalLowBits),
            },
            PrimitiveCastOp::ToInt
            | PrimitiveCastOp::BoolAtInt
            | PrimitiveCastOp::MemberAtInt
            | PrimitiveCastOp::BoolBesideInt => self.integer_cast(op, ty, dest),
            PrimitiveCastOp::ToString => is_text.then(|| self.text_cast(ty, dest)),
            PrimitiveCastOp::ParseFloat => {
                let is_parsed = *dest == Type::Float && self.is_text_type(ty);
                is_parsed.then_some(Cast::ParsedPrefix)
            }
            PrimitiveCastOp::FromCharCodes | PrimitiveCastOp::FromCodePoints => {
                let is_view = self.is_typed_array_view_class_type(ty)?;
                let is_list = matches!(self.mir.types.get(ty), Some(Type::List(_)));
                (is_text && (is_view || is_list)).then_some(Cast::Codes {
                    is_points: op == PrimitiveCastOp::FromCodePoints,
                    is_view,
                })
            }
            PrimitiveCastOp::ToJsNumber | PrimitiveCastOp::NumberOfAny => None,
        };
        Ok(decided.unwrap_or(
            if matches!(dest, Type::Unknown | Type::Union(_) | Type::Never) {
                Cast::Erased
            } else {
                Cast::Unconvertible
            },
        ))
    }

    /// `cast` where one side is an optional machine integer and the other an
    /// optional float.
    fn optional_machine_cast(&self, from: TypeId, to: TypeId, cast: Cast) -> Option<Cast> {
        let held = |ty| match self.mir.types.get(ty) {
            Some(Type::Optional(inner, _)) => self.mir.types.get(*inner),
            _ => None,
        };
        let is_pair = matches!(
            (held(from), held(to)),
            (Some(Type::FixedInt(_)), Some(Type::Float))
                | (Some(Type::Float), Some(Type::FixedInt(_)))
        );
        is_pair.then_some(cast)
    }

    /// The cast of a `ty` to an integer of the type `dest`.
    fn integer_cast(&self, op: PrimitiveCastOp, ty: TypeId, dest: &Type) -> Option<Cast> {
        let from = self.mir.types.get(ty)?;
        let keeps_flags = self.context.demand().has(Need::IntBools);
        if *dest == Type::PyInt {
            return Some(Cast::PythonInteger(match (op, from) {
                (PrimitiveCastOp::BoolAtInt, Type::Bool) => PythonIntegerOf::Flag,
                (PrimitiveCastOp::MemberAtInt, Type::Class { .. }) => PythonIntegerOf::Member,
                (PrimitiveCastOp::BoolBesideInt, Type::Bool) if keeps_flags => {
                    PythonIntegerOf::Flag
                }
                (PrimitiveCastOp::BoolBesideInt | PrimitiveCastOp::ToInt, Type::Bool) => {
                    PythonIntegerOf::FlagNumber
                }
                (PrimitiveCastOp::ToInt, Type::PyInt) if keeps_flags => PythonIntegerOf::Plain,
                (PrimitiveCastOp::ToInt, Type::PyInt) => PythonIntegerOf::Copied,
                _ => return None,
            }));
        }
        if op != PrimitiveCastOp::ToInt || *dest != Type::Int {
            return None;
        }
        if self.is_date(ty) {
            return Some(Cast::Integer(IntegerOf::Time));
        }
        if *from == Type::Int {
            return Some(Cast::Itself);
        }
        let rule = if *from == Type::Bool {
            IntegerOf::Flag
        } else if *from == Type::Float {
            IntegerOf::WholePart
        } else if from.is_text() {
            IntegerOf::ParsedText
        } else {
            return None;
        };
        Some(Cast::Integer(rule))
    }

    /// Whether `ty` is a `Date` here, or a type parameter that is one.
    pub(in crate::emitter) fn is_date(&self, ty: TypeId) -> bool {
        self.date_handle_expr(&RustExpr::path("smelt_date"), ty)
            .is_some()
    }

    /// `ToNumber` of a `ty`; `None` for a value the frontend converts otherwise.
    fn js_number(&self, ty: TypeId) -> Result<Option<NumberOf>, EmitError> {
        if self.may_convert_itself(ty) {
            return Ok(Some(NumberOf::Asked));
        }
        if let Some(arms) = self.number_arms(ty)? {
            return Ok(Some(arms));
        }
        Ok(Some(match self.mir.types.get(ty) {
            Some(Type::String | Type::PyStr) => NumberOf::Text,
            Some(Type::Union(_)) => NumberOf::Tag {
                union: self.concrete_union_members(ty).is_some().then_some(ty),
            },
            Some(
                Type::Unknown | Type::TypeParam { .. } | Type::IndexedAccess { .. } | Type::Never,
            ) if !self.is_date(ty) => NumberOf::Tag { union: None },
            Some(Type::Class { .. }) if self.is_erased_class_type(ty) => {
                NumberOf::Tag { union: None }
            }
            Some(Type::Optional(inner, _)) => {
                match self.js_number(self.mir.types.stored(*inner))? {
                    Some(present) => {
                        NumberOf::Optional(self.optional_absence(ty), *inner, Box::new(present))
                    }
                    None => return Ok(None),
                }
            }
            Some(
                Type::List(_)
                | Type::Tuple(_)
                | Type::Set(_)
                | Type::JsMap(..)
                | Type::Dict(..)
                | Type::Function(_)
                | Type::Future(_)
                | Type::Generator { .. }
                | Type::GeneratorResult { .. }
                | Type::Class { .. },
            ) if !self.is_date(ty) => NumberOf::ObjectText,
            _ => return self.float_of(ty),
        }))
    }

    /// Whether a value of type `ty` is erased, or an erased one that may be absent:
    /// nothing says that it is no `bigint`.
    pub(in crate::emitter) fn may_be_untyped_bigint(&self, ty: TypeId) -> bool {
        self.has_dynamic_shape(self.optional_inner_ty(ty).unwrap_or(ty))
    }

    /// The reading of each arm of the union `ty`; `None` for a type that is not
    /// an enum of the declared arms, or with an arm only its tag can answer for.
    fn number_arms(&self, ty: TypeId) -> Result<Option<NumberOf>, EmitError> {
        let Some(members) = self.concrete_union_members(ty) else {
            return Ok(None);
        };
        let mut arms = Vec::new();
        for member in members {
            match self.js_number(self.mir.types.stored(*member))? {
                Some(NumberOf::Tag { .. } | NumberOf::Asked) | None => return Ok(None),
                Some(rule) => arms.push((*member, rule)),
            }
        }
        Ok(Some(NumberOf::Arms { union: ty, arms }))
    }

    /// Python's `float` of a `ty`, and the numbers both languages read alike.
    fn float_of(&self, ty: TypeId) -> Result<Option<NumberOf>, EmitError> {
        if self.is_date(ty) {
            return Ok(Some(NumberOf::Time));
        }
        let tag = NumberOf::Tag {
            union: self.concrete_union_members(ty).is_some().then_some(ty),
        };
        Ok(Some(match self.mir.types.get(ty) {
            Some(Type::Float) => NumberOf::Itself,
            Some(Type::Int) => NumberOf::Integer,
            Some(Type::FixedInt(_)) => NumberOf::FixedInteger,
            Some(Type::Bool) => NumberOf::Flag,
            Some(Type::BigInt) => NumberOf::BigInteger,
            Some(Type::String | Type::PyStr) => NumberOf::ParsedText,
            Some(Type::None(absence)) => NumberOf::Absent(*absence),
            Some(Type::Optional(..)) => return self.js_number(ty),
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. } | Type::Never) => tag,
            _ if self.is_erased_class_type(ty) => tag,
            _ => return Ok(None),
        }))
    }

    /// The text of a `ty` as a value of the string type `dest`.
    fn text_cast(&self, ty: TypeId, dest: &Type) -> Cast {
        let is_python = self.absent_spelling() == AbsentSpelling::None;
        let python_text = |held: TypeId| match self.mir.types.get(held) {
            Some(Type::Bool) if is_python => Some(PythonText::Flag),
            Some(Type::Int) if is_python => Some(PythonText::Integer),
            Some(Type::Float) if is_python => Some(PythonText::Float),
            _ => None,
        };
        let (held, is_optional) = match self.mir.types.get(ty) {
            Some(Type::String | Type::PyStr) => return Cast::Itself,
            Some(Type::Symbol) if *dest == Type::String => return Cast::Text(TextOf::Symbol),
            Some(Type::Optional(inner, _)) => (*inner, true),
            _ => (ty, false),
        };
        Cast::Text(if self.is_date(ty) {
            TextOf::Date
        } else if let Some(of) = python_text(held) {
            TextOf::Python { of, is_optional }
        } else {
            TextOf::Any
        })
    }

    /// `operand` cast by `op` to `dest_ty`.
    ///
    /// # Errors
    /// When the operand or its conversion cannot be written.
    pub(in crate::emitter) fn primitive_cast_expr(
        &self,
        op: PrimitiveCastOp,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let cast = self.cast(op, operand, dest_ty)?;
        self.write_cast(&cast, operand, dest_ty)
    }

    /// Write `cast` of `operand`.
    fn write_cast(
        &self,
        cast: &Cast,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        Ok(match cast {
            Cast::Itself => self.operand_expr(operand)?,
            Cast::Primitive { hint, is_text } => {
                // The answer is read off the erased value, which a typed `T`
                // that is missing does not have.
                let primitive = RustExpr::chain(format!(
                    "smelt_erased_to_primitive({}, \"{hint}\")",
                    self.converted_operand_expr(operand)?.delimited(),
                ));
                if *is_text {
                    self.js_string_coercion_match_expr(&primitive, self.absent_spelling(), true)?
                } else {
                    primitive
                }
            }
            Cast::Truth => self.truthy_operand_expr(operand)?,
            Cast::NumberOfAny => RustExpr::chain(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "smelt_number_of_any({})",
                    self.converted_operand_expr(operand)?.looked_at().delimited()
                ),
            )),
            Cast::Number(rule) => self.write_operand_number(rule, operand)?,
            Cast::Integer(rule) => self.write_integer(*rule, operand)?,
            Cast::PythonInteger(rule) => {
                let value = self.operand_expr(operand)?;
                let int = crate::py_int::PY_INT_TYPE;
                match rule {
                    PythonIntegerOf::FlagNumber => {
                        RustExpr::chain(format!("{int}::from({})", value.delimited()))
                    }
                    PythonIntegerOf::Flag => {
                        RustExpr::chain(format!("{int}::Bool({})", value.delimited()))
                    }
                    PythonIntegerOf::Member => {
                        self.member_at_value(&value, self.operand_ty(operand)?, dest_ty)?
                    }
                    PythonIntegerOf::Plain => {
                        RustExpr::chain(format!("({}).plain()", value.delimited()))
                    }
                    PythonIntegerOf::Copied => value.cloned_value(),
                }
            }
            Cast::LowBits(width) => RustExpr::cast(format!(
                "{} as {width}",
                self.operand_expr(operand)?.as_cast_operand()
            )),
            Cast::OptionalLowBits => self
                .operand_expr(operand)?
                .postfix(".map(|value| value as i32)"),
            Cast::OptionalFloat => self.operand_expr(operand)?.postfix(".map(f64::from)"),
            Cast::Text(rule) => self.write_text(*rule, operand, dest_ty)?,
            Cast::Codes { is_points, is_view } => {
                let value = self.operand_expr(operand)?;
                let codes = if *is_view {
                    RustExpr::atom(format!("SmeltList::from({}.to_elements())", value.tight()))
                } else {
                    value
                };
                self.string_of_code_list(*is_points, &codes)
            }
            Cast::ParsedPrefix => RustExpr::chain(format!(
                "smelt_parse_float({})",
                self.operand_expr(operand)?.looked_at().delimited()
            )),
            Cast::Erased => self.erase(operand)?,
            Cast::Unconvertible => {
                self.context.note_emitted_need(Need::PanicRaise);
                let message = format!(
                    "Smelt cast: expected {}, got {}",
                    self.js_type_name(dest_ty),
                    self.js_type_name(self.operand_ty(operand)?)
                );
                RustExpr::chain(format!(
                    "smelt_panic_raise(SmeltPanic {{ class: \"TypeError\".to_owned(), message: {message:?}.to_owned() }})"
                ))
            }
        })
    }

    /// The whole number of `operand`.
    fn write_integer(&self, rule: IntegerOf, operand: &Operand) -> Result<RustExpr, EmitError> {
        let value = self.operand_expr(operand)?;
        Ok(match rule {
            IntegerOf::Flag => RustExpr::loose(format!(
                "if {} {{ 1_i64 }} else {{ 0_i64 }}",
                value.delimited()
            )),
            IntegerOf::WholePart => RustExpr::loose(format!(
                "({} as f64).trunc() as i64",
                value.as_cast_operand()
            )),
            IntegerOf::ParsedText => RustExpr::atom_on(
                &value,
                format!(
                    "{}.parse::<i64>().expect(\"int() parse failed\")",
                    value.tight()
                ),
            ),
            IntegerOf::Time => RustExpr::opaque(format!(
                "{}.get_time() as i64",
                self.date_handle(&value, self.operand_ty(operand)?)?.tight()
            )),
        })
    }

    /// The text of `operand`, as a value of the string type `dest_ty`.
    fn write_text(
        &self,
        rule: TextOf,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let text = match rule {
            TextOf::Any => return self.string_like_operand_expr(operand, "String"),
            TextOf::Symbol => return Ok(self.operand_expr(operand)?.postfix(".to_js_string()")),
            TextOf::Date => self.date_to_string_expr(smelt_hir::DateStringStyle::Full, operand)?,
            TextOf::Python {
                of,
                is_optional: false,
            } => of.of(&self.operand_expr(operand)?),
            TextOf::Python {
                of,
                is_optional: true,
            } => self.operand_expr(operand)?.postfix(format!(
                ".map_or_else(|| {:?}.to_owned(), |smelt_value| {})",
                self.absent_text_of(self.operand_ty(operand)?),
                of.of(&RustExpr::path("smelt_value")).delimited()
            )),
        };
        Ok(if self.mir.types.get(dest_ty) == Some(&Type::String) {
            RustExpr::chain(format!("JsString::from({})", text.delimited()))
        } else {
            text
        })
    }

    /// JavaScript's `ToNumber` of `operand`.
    ///
    /// # Errors
    /// When the operand cannot be written, or its type has no number.
    pub(super) fn to_number(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let ty = self.mir.types.stored(self.operand_ty(operand)?);
        let rule = self
            .js_number(ty)?
            .ok_or_else(|| EmitError::new("internal: the number of a type that has none"))?;
        self.write_operand_number(&rule, operand)
    }

    /// `operand` as the machine number `target` a numeric builtin takes:
    /// JavaScript converts an argument that is no number.
    ///
    /// # Errors
    /// When the operand cannot be written.
    pub(in crate::emitter) fn number_argument(
        &self,
        operand: &Operand,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if self.indexes_utf16() && !self.is_numeric_type(self.operand_ty(operand)?) {
            self.to_number(operand)
        } else {
            self.value_at_type(operand, target)
        }
    }

    /// [`Self::number_argument`] of `value`, an item of a list of `ty`.
    ///
    /// # Errors
    /// When the item cannot be converted.
    pub(in crate::emitter) fn number_item(
        &self,
        value: &RustExpr,
        ty: TypeId,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let rule = if self.indexes_utf16() && !self.is_numeric_type(ty) {
            self.js_number(self.mir.types.stored(ty))?
        } else {
            None
        };
        match rule {
            Some(number) => self.write_number(&number, value, ty),
            None => self.rendered_at_type(value, ty, target, &self.render_scope()),
        }
    }

    /// The number of `operand`.
    fn write_operand_number(
        &self,
        rule: &NumberOf,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        match rule {
            NumberOf::Asked => return self.write_converted_number(operand),
            NumberOf::BigInteger => {
                return Ok(RustExpr::chain(format!(
                    "smelt_bigint_to_number({})",
                    self.bigint_ref_expr(operand)?.delimited()
                )));
            }
            NumberOf::Tag { .. } | NumberOf::Optional(..) => {
                // A `T` is read by the tag of its erased copy.
                if let Some(copy) = self.lifted_param_copy(operand)? {
                    return self.write_tag_number(&copy);
                }
            }
            NumberOf::Itself
            | NumberOf::Integer
            | NumberOf::FixedInteger
            | NumberOf::Flag
            | NumberOf::Text
            | NumberOf::ParsedText
            | NumberOf::Time
            | NumberOf::ObjectText
            | NumberOf::Absent(_)
            | NumberOf::Arms { .. } => {}
        }
        self.write_number(
            rule,
            &self.operand_expr(operand)?,
            self.operand_ty(operand)?,
        )
    }

    /// The number of `value`, of type `ty`.
    fn write_number(
        &self,
        rule: &NumberOf,
        value: &RustExpr,
        ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        Ok(match rule {
            NumberOf::Itself => value.clone(),
            NumberOf::Integer => RustExpr::atom(format!("({} as f64)", value.as_cast_operand())),
            NumberOf::FixedInteger => RustExpr::cast(format!("{} as f64", value.as_cast_operand())),
            NumberOf::Flag => {
                RustExpr::loose(format!("if {} {{ 1.0 }} else {{ 0.0 }}", value.delimited()))
            }
            NumberOf::BigInteger => RustExpr::chain(format!(
                "smelt_bigint_to_number({})",
                value.borrowed_value().delimited()
            )),
            NumberOf::Text => string_to_number_call(value, self.indexes_utf16()),
            NumberOf::ParsedText => RustExpr::atom_on(
                value,
                format!(
                    "{}.parse::<f64>().expect(\"float() parse failed\")",
                    value.tight()
                ),
            ),
            NumberOf::Time => self.date_handle(value, ty)?.postfix(".get_time()"),
            NumberOf::ObjectText => {
                let text = self
                    .object_string_text(value, ty)?
                    .ok_or_else(|| EmitError::new("object type without a string form"))?;
                let text = if self.indexes_utf16() {
                    RustExpr::chain(format!("JsString::from({})", text.delimited()))
                } else {
                    text
                };
                string_to_number_call(&text, self.indexes_utf16())
            }
            NumberOf::Absent(absence) => RustExpr::path(absent_number(*absence)),
            NumberOf::Tag { union } => {
                let erased = match union {
                    Some(union_ty) => self.erased_to_inspect(value, *union_ty)?,
                    None => value.clone(),
                };
                self.write_tag_number(&erased)?
            }
            NumberOf::Asked => self.write_tag_number(&self.erase_rendered(value, ty)?)?,
            NumberOf::Optional(absence, inner, present) => {
                let absent = absent_number(*absence);
                if **present == NumberOf::Itself {
                    value.postfix(format!(".unwrap_or({absent})"))
                } else {
                    let number =
                        self.write_number(present, &RustExpr::path("smelt_value"), *inner)?;
                    value.postfix(format!(
                        ".map_or({absent}, |smelt_value| {})",
                        number.delimited()
                    ))
                }
            }
            NumberOf::Arms { union, arms } => {
                let name = self.union_name(*union);
                let mut written = Vec::new();
                for (index, (member, arm)) in arms.iter().enumerate() {
                    written.push(format!(
                        "{name}::M{index}(smelt_arm) => {}",
                        self.write_arm_number(arm, *member)?.delimited()
                    ));
                }
                RustExpr::atom(format!(
                    "match &{} {{ {} }}",
                    value.inspected().tight(),
                    written.join(", ")
                ))
            }
        })
    }

    /// The number of the union arm behind the reference `smelt_arm`.
    fn write_arm_number(&self, rule: &NumberOf, ty: TypeId) -> Result<RustExpr, EmitError> {
        let arm = RustExpr::path("smelt_arm");
        let copied = RustExpr::loose("*smelt_arm");
        Ok(match rule {
            NumberOf::Itself | NumberOf::Integer | NumberOf::FixedInteger | NumberOf::Flag => {
                self.write_number(rule, &copied, ty)?
            }
            NumberOf::BigInteger => RustExpr::chain("smelt_bigint_to_number(smelt_arm)"),
            NumberOf::Text => string_to_number_call(&copied, self.indexes_utf16()),
            NumberOf::ParsedText
            | NumberOf::Time
            | NumberOf::ObjectText
            | NumberOf::Absent(_)
            | NumberOf::Tag { .. }
            | NumberOf::Asked
            | NumberOf::Optional(..)
            | NumberOf::Arms { .. } => self.write_number(rule, &arm, ty)?,
        })
    }

    /// The `Date` behind `value`.
    fn date_handle(&self, value: &RustExpr, ty: TypeId) -> Result<RustExpr, EmitError> {
        self.date_handle_expr(&value.read_in_place(), ty)
            .ok_or_else(|| EmitError::new("internal: the time value of what is no date"))
    }

    /// The number of the erased `value`, by its tag.
    fn write_tag_number(&self, value: &RustExpr) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::chain(self.carrier_format(
            self.carrier()?,
            format_args!(
                "smelt_unknown_to_number({})",
                value.borrowed_value().delimited()
            ),
        )))
    }
}

/// The number an absent value converts to in JavaScript.
const fn absent_number(absence: Absence) -> &'static str {
    match absence {
        Absence::Null | Absence::Declined => "0.0",
        Absence::Undefined => "f64::NAN",
    }
}
