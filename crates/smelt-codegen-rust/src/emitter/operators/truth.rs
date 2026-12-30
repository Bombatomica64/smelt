//! Whether a value is truthy, in JavaScript and in Python.
//!
//! [`Truth`] says how the values of a type are tested. A test only looks at the
//! value, so none is copied or erased for it, unless its type is only known when
//! the program runs.

use smelt_hir::{Type, TypeId};
use smelt_mir::{Constant, Operand};

use super::super::FunctionEmitter;
use super::super::bigint::TagReading;
use crate::EmitError;
use crate::rust::RustExpr;

/// How a value is tested.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Truth {
    /// It is a `bool`.
    Flag,
    /// A machine integer: not zero.
    Integer,
    /// A `BigInt`: not zero.
    BigInteger,
    /// A Python number or value, by the runtime's own test.
    Python {
        /// Whether it is an `int`, and not a value of any type.
        is_int: bool,
    },
    /// A float: neither zero nor `NaN`.
    Number,
    /// A text: not empty.
    Text,
    /// A property key: not the empty text.
    Key,
    /// Every value is truthy.
    Always,
    /// No value is.
    Never,
    /// A union: the test of the arm it holds.
    Arms {
        /// The union.
        union: TypeId,
        /// The test of each arm.
        arms: Vec<Self>,
    },
    /// An erased value: by its tag.
    Tag {
        /// Whether it is a union, erased for the test.
        is_union: bool,
    },
    /// An optional: present, and its value passes.
    Present(Box<Self>),
}

impl Truth {
    /// Whether no value is asked by the tag of its erased form.
    pub(in crate::emitter) fn is_typed(&self) -> bool {
        match self {
            Self::Flag
            | Self::Integer
            | Self::BigInteger
            | Self::Python { .. }
            | Self::Number
            | Self::Text
            | Self::Key
            | Self::Always
            | Self::Never => true,
            Self::Arms { arms, .. } => arms.iter().all(Self::is_typed),
            Self::Tag { .. } => false,
            Self::Present(held) => held.is_typed(),
        }
    }
}

/// What a test that every value passes, or none, does with the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Untested {
    /// Nothing: reading it has no effect.
    Dropped,
    /// It is read all the same.
    Read,
}

/// The arms of a match over an erased value that say whether it is truthy,
/// each pattern in `open` and `close`.
fn tag_arms(open: &str, close: &str, big_integer: &str) -> String {
    let arm = |pattern: &str, test: &str| format!("{open}{pattern}{close} => {test}");
    format!(
        "{}, {}, {}, {big_integer}{open}SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_){close} => true",
        arm("SmeltUnknown::Bool(smelt_value)", "*smelt_value"),
        arm(
            "SmeltUnknown::Number(smelt_value)",
            "*smelt_value != 0.0 && !smelt_value.is_nan()"
        ),
        arm(
            "SmeltUnknown::String(smelt_value)",
            "!smelt_value.is_empty()"
        ),
    )
}

impl Truth {
    /// Whether it asks nothing of the value.
    fn is_constant(&self) -> bool {
        match self {
            Self::Always | Self::Never => true,
            Self::Arms { arms, .. } => arms.iter().all(|arm| *arm == Self::Always),
            Self::Flag
            | Self::Integer
            | Self::BigInteger
            | Self::Python { .. }
            | Self::Number
            | Self::Text
            | Self::Key
            | Self::Tag { .. }
            | Self::Present(_) => false,
        }
    }

    /// The test of the value behind the reference `value`; `None` for a rule
    /// that needs more than one look at it.
    fn of_reference(&self, value: &str) -> Option<String> {
        Some(match self {
            Self::Flag => format!("*{value}"),
            Self::Integer => format!("*{value} != 0"),
            Self::BigInteger => format!("!::num_traits::Zero::is_zero({value})"),
            Self::Python { .. } => format!("{value}.truthy()"),
            Self::Number => format!("*{value} != 0.0 && !{value}.is_nan()"),
            Self::Text => format!("!{value}.is_empty()"),
            Self::Key => {
                format!("{value}.as_string().is_none_or(|smelt_text| !smelt_text.is_empty())")
            }
            Self::Always => "true".to_owned(),
            Self::Never => "false".to_owned(),
            Self::Arms { .. } | Self::Tag { .. } | Self::Present(_) => return None,
        })
    }
}

impl FunctionEmitter<'_> {
    /// How a value of type `ty` is tested.
    ///
    /// # Errors
    /// When the type is not in the program.
    pub(in crate::emitter) fn truth(&self, ty: TypeId) -> Result<Truth, EmitError> {
        let stored = self.mir.types.stored(ty);
        Ok(match self.mir.types.get(stored) {
            Some(Type::Bool) => Truth::Flag,
            Some(Type::Int | Type::FixedInt(_)) => Truth::Integer,
            Some(Type::BigInt) => Truth::BigInteger,
            Some(Type::PyInt) => Truth::Python { is_int: true },
            Some(Type::PyValue) => Truth::Python { is_int: false },
            Some(Type::Float) => Truth::Number,
            Some(Type::String | Type::PyStr | Type::Variants(_)) => Truth::Text,
            Some(Type::PropKey) => Truth::Key,
            Some(Type::None(_)) => Truth::Never,
            Some(Type::Union(_)) => self.union_truth(stored)?,
            // A `T: DateLike` is a `Date`, which is an object.
            Some(Type::TypeParam { .. })
                if self
                    .date_handle_expr(&RustExpr::path("smelt_date"), stored)
                    .is_some() =>
            {
                Truth::Always
            }
            Some(
                Type::Unknown | Type::IndexedAccess { .. } | Type::TypeParam { .. } | Type::Never,
            ) => Truth::Tag { is_union: false },
            Some(Type::Optional(inner, _)) => {
                let inner_ty = self.mir.types.stored(*inner);
                // A present value of a type with no layout (`then?: Function`)
                // is whatever the object held there, `null` included.
                if self.is_erased_class_type(inner_ty) {
                    Truth::Present(Box::new(Truth::Tag { is_union: false }))
                } else if matches!(self.mir.types.get(inner_ty), Some(Type::None(_))) {
                    Truth::Never
                } else {
                    Truth::Present(Box::new(self.truth(inner_ty)?))
                }
            }
            // Every object is truthy, an empty list and record included, and
            // every symbol.
            Some(
                Type::Symbol
                | Type::Class { .. }
                | Type::Function(_)
                | Type::List(_)
                | Type::Tuple(_)
                | Type::Dict(_, _)
                | Type::JsMap(_, _)
                | Type::Set(_)
                | Type::Future(_)
                | Type::Generator { .. }
                | Type::GeneratorResult { .. }
                // Never reached: a mapped type is stored as its base.
                | Type::Mapped(_),
            ) => Truth::Always,
            None => return Err(EmitError::new("truthiness of a type that is unknown")),
        })
    }

    /// How the union `ty` is tested: by the arm it holds, where its values are an
    /// enum of the declared arms and each of them has a test.
    ///
    /// A union kept erased can also hold `undefined`, which a keyed read of a
    /// missing entry gives whatever the declared type says, so its tag is tested.
    fn union_truth(&self, ty: TypeId) -> Result<Truth, EmitError> {
        let Some(members) = self.concrete_union_members(ty) else {
            return Ok(Truth::Tag { is_union: false });
        };
        let arms = members
            .iter()
            .map(|member| self.truth(*member))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(if arms.iter().any(|arm| arm.of_reference("").is_none()) {
            Truth::Tag { is_union: true }
        } else {
            Truth::Arms { union: ty, arms }
        })
    }

    /// The match over the arms of `union`, behind the reference `reference`.
    fn write_arms_truth(&self, reference: &str, union: TypeId, arms: &[Truth]) -> String {
        let name = self.union_name(union);
        let mut always = Vec::new();
        let mut tested = Vec::new();
        for (index, arm) in arms.iter().enumerate() {
            if *arm == Truth::Always {
                always.push(format!("{name}::M{index}(_)"));
            } else if let Some(test) = arm.of_reference("smelt_arm") {
                tested.push(format!("{name}::M{index}(smelt_arm) => {test}"));
            }
        }
        if !always.is_empty() {
            tested.push(format!("{} => true", always.join(" | ")));
        }
        format!("match {reference} {{ {} }}", tested.join(", "))
    }

    /// Whether the optional `value` is present and its value passes `present`.
    fn write_present_truth(
        &self,
        present: &Truth,
        value: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let looked_at = value.inspected();
        if *present == Truth::Never {
            return Ok(RustExpr::path("false"));
        }
        if present.is_constant() {
            return Ok(looked_at.postfix(".is_some()"));
        }
        let is_some_and = |test: &str| looked_at.postfix(format!(".as_ref().is_some_and({test})"));
        Ok(match present {
            Truth::Flag => {
                RustExpr::atom(format!("matches!({}, Some(true))", looked_at.delimited()))
            }
            Truth::Python { is_int } => is_some_and(if *is_int {
                "SmeltPyInt::truthy"
            } else {
                "SmeltPyValue::truthy"
            }),
            Truth::Arms { union, arms } => is_some_and(&format!(
                "|smelt_value| {}",
                self.write_arms_truth("smelt_value", *union, arms)
            )),
            Truth::Tag { is_union } => {
                let erased = if *is_union {
                    ".map(|smelt_value| smelt_value.into_smelt_unknown())"
                } else {
                    ""
                };
                let read = if *is_union {
                    value.cloned_value()
                } else {
                    value.read_in_place()
                };
                RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match &{}{erased} {{ None => false, Some(SmeltUnknown::Null) | Some(SmeltUnknown::Undefined) => false, {} }}",
                    read.tight(),
                    tag_arms("Some(", ")", &self.present_tag_arms(TagReading::Truth)),
                )))
            }
            Truth::Present(_) => RustExpr::atom(format!(
                "match {} {{ Some(smelt_value) => {}, None => false }}",
                value.cloned_value().tight(),
                self.write_truth(present, &RustExpr::path("smelt_value"), Untested::Dropped)?
                    .delimited()
            )),
            Truth::Integer
            | Truth::BigInteger
            | Truth::Number
            | Truth::Text
            | Truth::Key
            | Truth::Always
            | Truth::Never => {
                let test = present.of_reference("smelt_value").unwrap_or_default();
                is_some_and(&format!("|smelt_value| {test}"))
            }
        })
    }

    /// Whether `value` is truthy, as `truth` says.
    pub(in crate::emitter) fn write_truth(
        &self,
        truth: &Truth,
        value: &RustExpr,
        untested: Untested,
    ) -> Result<RustExpr, EmitError> {
        if truth.is_constant() {
            let answer = *truth != Truth::Never;
            return Ok(match untested {
                Untested::Dropped => RustExpr::path(answer.to_string()),
                Untested::Read => {
                    RustExpr::atom(format!("{{ let _ = ({}); {answer} }}", value.delimited()))
                }
            });
        }
        Ok(match truth {
            Truth::Flag => value.clone(),
            Truth::Integer => RustExpr::loose(format!("{} != 0", value.as_binary_operand())),
            Truth::BigInteger => RustExpr::loose(format!(
                "!::num_traits::Zero::is_zero({})",
                value.borrowed_value().delimited()
            )),
            Truth::Python { .. } => RustExpr::chain(format!("({}).truthy()", value.delimited())),
            Truth::Number => RustExpr::atom(format!(
                "{{ let smelt_number = {}; smelt_number != 0.0 && !smelt_number.is_nan() }}",
                value.delimited()
            )),
            Truth::Text => RustExpr::loose(format!("!{}.is_empty()", value.inspected().tight())),
            Truth::Key => value
                .inspected()
                .postfix(".as_string().is_none_or(|smelt_text| !smelt_text.is_empty())"),
            Truth::Arms { union, arms } => RustExpr::atom(self.write_arms_truth(
                &format!("&{}", value.inspected().tight()),
                *union,
                arms,
            )),
            Truth::Tag { is_union } => {
                let erased = if *is_union {
                    value.cloned_value().postfix(".into_smelt_unknown()")
                } else {
                    value.clone()
                };
                RustExpr::atom(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "match {} {{ SmeltUnknown::Null | SmeltUnknown::Undefined => false, {} }}",
                        erased.looked_at().delimited(),
                        tag_arms("", "", &self.optional_tag_arms(TagReading::Truth)),
                    ),
                ))
            }
            Truth::Present(present) => self.write_present_truth(present, value)?,
            Truth::Always | Truth::Never => RustExpr::path((*truth == Truth::Always).to_string()),
        })
    }

    /// Whether `value` of type `ty` is truthy, reading it once.
    pub(in crate::emitter) fn value_truthy_expr(
        &self,
        value: &RustExpr,
        ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        self.write_truth(&self.truth(ty)?, value, Untested::Read)
    }

    /// Whether `operand` is truthy.
    pub(in crate::emitter) fn truthy_operand_expr(
        &self,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        // A literal has no type of its own to call `is_nan` on.
        if let Operand::Const(Constant::Float(number)) = operand {
            let is_truthy = *number != 0.0_f64 && !number.is_nan();
            return Ok(RustExpr::path(is_truthy.to_string()));
        }
        // A `T` is tested by the tag of its erased copy.
        if self
            .date_handle_expr(&RustExpr::path("smelt_date"), self.operand_ty(operand)?)
            .is_none()
            && let Some(copy) = self.lifted_param_copy(operand)?
        {
            return self.write_truth(&Truth::Tag { is_union: false }, &copy, Untested::Dropped);
        }
        let truth = self.truth(self.operand_ty(operand)?)?;
        if truth == Truth::BigInteger {
            return Ok(RustExpr::loose(format!(
                "!::num_traits::Zero::is_zero({})",
                self.bigint_ref_expr(operand)?.delimited()
            )));
        }
        let value = self.operand_expr(operand)?;
        // The answer may need no look at the value, which a stray property
        // still has to be read for.
        let untested = if self.reads_stray_property(operand)? {
            Untested::Read
        } else {
            Untested::Dropped
        };
        self.write_truth(&truth, &value, untested)
    }
}
