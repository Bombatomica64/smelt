//! What it takes to use a value of one type where another is wanted, decided
//! before anything is written.
//!
//! [`FunctionEmitter::convert`] looks at two types and the scope of the slot
//! and answers a [`Conversion`], which is data: it holds no Rust text.
//! [`FunctionEmitter::write_conversion`] writes it. A decision never reads the
//! text of the value, so the same two types always convert the same way,
//! wherever the value came from.
//!
//! The source is read in the scope of the function being written, where its
//! value is; the target in the scope of its slot, which a callee may own.
//!
//! # What is not decided here yet
//!
//! [`Undecided`] names the pairs whose rules still decide while they write. Each
//! arm is one entry point of [`super`]; when its rules answer a `Conversion`
//! instead, the arm goes. `Undecided::Union` is first of them: its rules may
//! decline, and [`FunctionEmitter::convert_past_unions`] then decides.

use smelt_hir::{IntWidth, Type, TypeId};

use super::super::FunctionEmitter;
use super::super::python_value::PythonStep;
use super::super::render_scope::RenderScope;
use crate::EmitError;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use crate::type_substitution::TypeSubstitution;

/// How a value of one type becomes one of another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Conversion {
    /// It is one already.
    Same,
    /// The property key a value names.
    Key {
        /// Whether the value is erased first: its own type does not convert.
        through_erased: bool,
    },
    /// The string key each arm of a union of keys names.
    KeyOfUnion,
    /// Between a Python `int` and a machine number.
    PyInt(PyIntStep),
    /// Into or out of a Python value of no static type.
    Python(PythonStep),
    /// Whether the value is truthy.
    Truth,
    /// Between two machine numbers, or a number and its text.
    Number(NumberStep),
    /// Between the text of two languages.
    Text(TextStep),
    /// A present value in this many layers of `Option`.
    Present {
        /// How many.
        layers: u8,
    },
    /// Erased, then taken at the target.
    ThroughErased,
    /// Decided while it is written; see the module documentation.
    Undecided(Undecided),
}

/// A conversion between a Python `int` and a machine number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum PyIntStep {
    /// A `bool` that stays one inside the `int`.
    Bool,
    /// An integer or a `bool` as the `int` it equals.
    Exact,
    /// The whole part of a float.
    WholePart,
    /// The nearest double, infinite past its range.
    NearestFloat,
    /// A machine position the frontend proved in range.
    Position,
}

/// A conversion between machine numbers, or between a number and its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum NumberStep {
    /// An integer as the double it equals.
    IntToFloat,
    /// The whole part of a double.
    FloatToInt,
    /// A double the frontend proved to be in range of the fixed width.
    FloatToFixed(IntWidth),
    /// JavaScript's `Number(text)`, of a JavaScript string or not.
    Parsed {
        /// Whether the text is a JavaScript string.
        js: bool,
    },
    /// The text of a number or a boolean.
    Printed {
        /// Whether the text is a JavaScript string.
        js: bool,
    },
}

/// A conversion of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum TextStep {
    /// A JavaScript string, UTF-16, as a Python one.
    JsToPython,
    /// A Python string, UTF-8, as a JavaScript one.
    PythonToJs,
    /// The `str` of a Python exception or of its arguments.
    OfException,
}

/// The pairs whose rules decide while they write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Undecided {
    /// One side is a union with an enum, or the source is an instance of a
    /// class that extends the container wanted. These rules may decline.
    Union,
    /// A function at a record that can be called.
    CallableInterface,
    /// A regular expression match at a list.
    MatchView,
    /// A value of a runtime class at a type read off an erased object.
    HostValue,
    /// A record at a dictionary.
    RecordAsDict,
    /// A function at its own type, whose handle may be borrowed.
    OwnCallable,
    /// Every other pair: two containers, callables, records or optionals, and
    /// the erased value on either side.
    Structure,
}

impl FunctionEmitter<'_> {
    /// How a value of type `source` becomes one of type `target`, a type of a
    /// slot read in `scope`. Neither is a mapped type.
    ///
    /// # Errors
    /// A type the program does not have.
    pub(in crate::emitter) fn convert(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Conversion, EmitError> {
        let types = &self.mir.types;
        if source != target && types.get(target) == Some(&Type::PropKey) {
            return Ok(Conversion::Key {
                through_erased: !self.converts_to_prop_key_directly(source),
            });
        }
        if let Some(step) = self.py_int_step(source, target) {
            return Ok(Conversion::PyInt(step));
        }
        if let Some(step) = self.python_step(source, target, scope) {
            return Ok(Conversion::Python(step));
        }
        if types.get(target) == Some(&Type::String) && self.is_union_of_keys(source) {
            return Ok(Conversion::KeyOfUnion);
        }
        // A value asked for at `bool` is a truthiness test, not a cast: that is
        // what JavaScript does wherever a boolean is expected. It comes before
        // the union rules: a union read at `bool` is its truthiness, not its
        // `bool` arm, and for a union a guard narrowed to that arm the two
        // agree. An erased value is tested by its own rules.
        if types.get(target) == Some(&Type::Bool)
            && !matches!(
                types.get(source),
                Some(Type::Bool | Type::Unknown | Type::TypeParam { .. })
            )
        {
            return Ok(Conversion::Truth);
        }
        if self.concrete_union_members(source).is_some()
            || self.concrete_union_members(target).is_some()
            || self.enters_as_container(source, target)
        {
            return Ok(Conversion::Undecided(Undecided::Union));
        }
        self.convert_past_unions(source, target)
    }

    /// [`Self::convert`] of a pair that the rules of [`Undecided::Union`] are
    /// not about, or decline.
    ///
    /// # Errors
    /// As [`Self::convert`].
    pub(super) fn convert_past_unions(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Result<Conversion, EmitError> {
        let types = &self.mir.types;
        // A typed function, or a union of them whose arms take different
        // arguments, at the variadic erased signature: its own erasure builds
        // the variadic callable.
        let typed_function = matches!(
            types.get(source),
            Some(Type::Function(function)) if !self.is_erased_unknown_rest_function(function)
        );
        if (typed_function || self.concrete_union_members(source).is_some())
            && let Some(Type::Function(function)) = types.get(target)
            && self.is_erased_unknown_rest_function(function)
        {
            return Ok(Conversion::ThroughErased);
        }
        if matches!(types.get(source), Some(Type::Function(_)))
            && self.is_callable_interface(target)?
        {
            return Ok(Conversion::Undecided(Undecided::CallableInterface));
        }
        let is_function = matches!(types.get(target), Some(Type::Function(_)));
        if source == target && !is_function && !self.call_rebinds(source) {
            return Ok(Conversion::Same);
        }
        if let Some(layers) = self.layers_over_parameter(source, target) {
            return Ok(Conversion::Present { layers });
        }
        if let Some(step) = self.number_step(source, target) {
            return Ok(Conversion::Number(step));
        }
        if let Some(step) = self.text_step(source, target) {
            return Ok(Conversion::Text(step));
        }
        Ok(Conversion::Undecided(
            if self.is_seen_as_match_array(source, target)? {
                Undecided::MatchView
            } else if self.host_value_reads_erased(source, target) {
                Undecided::HostValue
            } else if self.record_reads_as_dict(source, target) {
                Undecided::RecordAsDict
            } else if source == target && is_function {
                Undecided::OwnCallable
            } else {
                Undecided::Structure
            },
        ))
    }

    /// How `source` and `target` are stored and how one becomes the other, in
    /// this function's own scope, for the unit tests.
    #[cfg(test)]
    pub(crate) fn decisions_between(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Result<(String, String, String), EmitError> {
        let scope = self.render_scope();
        Ok((
            format!("{:?}", self.representation(source, &scope.substitution())?),
            format!("{:?}", self.representation(target, &scope.substitution())?),
            format!("{:?}", self.convert(source, target, &scope)?),
        ))
    }

    /// The conversion between a Python `int` and a machine number.
    fn py_int_step(&self, source: TypeId, target: TypeId) -> Option<PyIntStep> {
        let types = &self.mir.types;
        Some(match (types.get(source)?, types.get(target)?) {
            // A program that stores no `bool` in an `int` has no such arm, and
            // takes one only as an operand, where it is its number.
            (Type::Bool, Type::PyInt) if self.context.demand().has(Need::IntBools) => {
                PyIntStep::Bool
            }
            (Type::Int | Type::FixedInt(_) | Type::Bool, Type::PyInt) => PyIntStep::Exact,
            // A `NaN` or an infinity has no `int`; this crossing from a
            // TypeScript `number` reads it as `0`.
            (Type::Float, Type::PyInt) => PyIntStep::WholePart,
            // A Python `float(n)` raises instead, through its own checked cast.
            (Type::PyInt, Type::Float) => PyIntStep::NearestFloat,
            (Type::PyInt, Type::Int) => PyIntStep::Position,
            _ => return None,
        })
    }

    /// The conversion between two machine numbers, or a number and its text.
    fn number_step(&self, source: TypeId, target: TypeId) -> Option<NumberStep> {
        let types = &self.mir.types;
        let is_js = |text: &Type| *text == Type::String;
        Some(match (types.get(source)?, types.get(target)?) {
            (Type::Int | Type::FixedInt(_), Type::Float) => NumberStep::IntToFloat,
            (Type::Float, Type::Int) => NumberStep::FloatToInt,
            // Reached only for a value the TypeScript frontend proved to be in
            // range (`lowering::int32`), so the narrowing cast is exact.
            (Type::Float, Type::FixedInt(width)) => NumberStep::FloatToFixed(*width),
            (text, Type::Float) if text.is_text() => NumberStep::Parsed { js: is_js(text) },
            (Type::Bool | Type::Int | Type::FixedInt(_) | Type::Float, text) if text.is_text() => {
                NumberStep::Printed { js: is_js(text) }
            }
            _ => return None,
        })
    }

    /// The conversion of text between two languages. A frontend marks each
    /// crossing with a `TypeAssert` to the receiving language's type.
    fn text_step(&self, source: TypeId, target: TypeId) -> Option<TextStep> {
        let types = &self.mir.types;
        match (types.get(source)?, types.get(target)?) {
            (Type::String, Type::PyStr) => Some(TextStep::JsToPython),
            (Type::PyStr, Type::String) => Some(TextStep::PythonToJs),
            (_, Type::PyStr)
                if self.is_py_exception_type(source) || self.is_py_exception_args_type(source) =>
            {
                Some(TextStep::OfException)
            }
            _ => None,
        }
    }

    /// The layers of `Option` that `target` puts around `source`, a type
    /// parameter the function declares: a value of it is present in every one.
    /// It is no erased value, so it has no tag to look at.
    fn layers_over_parameter(&self, source: TypeId, target: TypeId) -> Option<u8> {
        let types = &self.mir.types;
        if !matches!(types.get(source), Some(Type::TypeParam { .. }))
            || !matches!(types.get(target), Some(Type::Optional(..)))
        {
            return None;
        }
        // Asked without recording an erasure: only what is written is one.
        let names = self.current_function_type_params();
        let erased = self.erased_at(source, &TypeSubstitution::lexical(&names));
        if !matches!(erased, Ok(None)) {
            return None;
        }
        let (base, undefined, null) = smelt_hir::type_normalize::peel_optional(types, target);
        (base == source).then_some(if undefined && null { 2 } else { 1 })
    }

    /// Write `conversion`, which is [`Self::convert`] of `ends`, of the value
    /// `value`.
    ///
    /// # Errors
    /// When a part of the value cannot be written.
    pub(in crate::emitter) fn write_conversion(
        &self,
        conversion: Conversion,
        value: &RustExpr,
        ends: (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (source, target) = ends;
        match conversion {
            Conversion::Same => Ok(value.clone()),
            Conversion::Key { through_erased } => {
                let named = if through_erased {
                    self.erase_rendered(value, source)?
                } else {
                    value.clone()
                };
                Ok(RustExpr::chain(format!(
                    "SmeltToPropKey::smelt_to_prop_key(&({}))",
                    named.delimited()
                )))
            }
            Conversion::KeyOfUnion => self.key_of_union(value, source),
            Conversion::PyInt(step) => Ok(write_py_int(step, value)),
            Conversion::Python(step) => self.write_python_step(step, value, ends, scope),
            Conversion::Truth => self.value_truthy_expr(value, source),
            Conversion::Number(step) => Ok(write_number(step, value)),
            Conversion::Text(step) => Ok(write_text(step, value)),
            Conversion::Present { layers } => {
                let text = value.cloned_value().delimited().to_owned();
                Ok(RustExpr::chain(
                    (0..layers).fold(text, |inner, _| format!("Some({inner})")),
                ))
            }
            Conversion::ThroughErased => {
                let erased = self.erase_rendered(value, source)?;
                self.extract_rendered(&erased, target, scope)
            }
            Conversion::Undecided(rules) => self.write_undecided(rules, value, ends, scope),
        }
    }

    /// Write a conversion by the rules that decide it as they write.
    fn write_undecided(
        &self,
        rules: Undecided,
        value: &RustExpr,
        ends: (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (source, target) = ends;
        let written = match rules {
            Undecided::Union => {
                if let Some(entered) = self.container_from_instance(value, ends, scope)? {
                    return Ok(entered);
                }
                if let Some(injected) = self.inject_union_value(value, source, target, scope)? {
                    return Ok(injected);
                }
                if let Some(projected) = self.project_union_value(value, source, target)? {
                    return Ok(projected);
                }
                let rest = self.convert_past_unions(source, target)?;
                return self.write_conversion(rest, value, ends, scope);
            }
            Undecided::CallableInterface => {
                self.callable_interface_from_function_expr(None, value, ends, scope)?
            }
            Undecided::MatchView => self.match_array_view_expr(value, source, target, scope)?,
            Undecided::HostValue => {
                let erased = RustExpr::atom(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "({}).into_smelt_unknown()",
                        value.cloned_value().delimited()
                    ),
                ));
                let unknown = self.type_id(Type::Unknown)?;
                Some(self.rendered_at_type(&erased, unknown, target, scope)?)
            }
            // The object of the record's fields, and the dictionary taken from
            // an erased object: the two conversions an erased value of this
            // shape takes.
            Undecided::RecordAsDict => {
                let erased = match self.map_view_of_instance(value, source, target)? {
                    Some(view) => view,
                    None => self.erase_rendered(value, source)?,
                };
                let unknown = self.type_id(Type::Unknown)?;
                Some(self.rendered_at_type(&erased, unknown, target, scope)?)
            }
            Undecided::OwnCallable if value.is_borrowed_callback() => {
                Some(self.borrowed_function_handle_expr(value, target)?)
            }
            Undecided::OwnCallable => Some(value.cloned_value()),
            Undecided::Structure => {
                let owned = value.cloned_value();
                Some(self.rendered_at_same_container(value, source, target, scope, owned)?)
            }
        };
        written.ok_or_else(|| {
            EmitError::new(format!(
                "internal: the rules of {rules:?} did not write what they were chosen for"
            ))
        })
    }
}

/// Write a conversion between a Python `int` and a machine number.
fn write_py_int(step: PyIntStep, value: &RustExpr) -> RustExpr {
    let int = crate::py_int::PY_INT_TYPE;
    let text = value.delimited();
    RustExpr::chain(match step {
        PyIntStep::Bool => format!("{int}::Bool({text})"),
        PyIntStep::Exact => format!("{int}::from({text})"),
        PyIntStep::WholePart => format!("{int}::from_f64({text}).unwrap_or_default()"),
        PyIntStep::NearestFloat => format!("({text}).to_f64_lossy()"),
        PyIntStep::Position => format!("({text}).to_i64_saturating()"),
    })
}

/// Write a conversion between machine numbers, or a number and its text.
fn write_number(step: NumberStep, value: &RustExpr) -> RustExpr {
    match step {
        NumberStep::IntToFloat => RustExpr::atom(format!("({} as f64)", value.as_cast_operand())),
        NumberStep::FloatToInt => RustExpr::atom(format!(
            "(({} as f64).trunc() as i64)",
            value.as_cast_operand()
        )),
        NumberStep::FloatToFixed(width) => RustExpr::atom(format!(
            "({} as {})",
            value.as_cast_operand(),
            width.rust_name()
        )),
        NumberStep::Parsed { js } => super::super::primitive_cast::string_to_number_call(value, js),
        NumberStep::Printed { js: true } => {
            RustExpr::chain(format!("JsString::from({}.to_string())", value.tight()))
        }
        NumberStep::Printed { js: false } => value.postfix(".to_string()"),
    }
}

/// Write a conversion of text.
fn write_text(step: TextStep, value: &RustExpr) -> RustExpr {
    match step {
        TextStep::JsToPython => value.cloned_value().postfix(".to_string_lossy()"),
        TextStep::PythonToJs => RustExpr::atom(format!(
            "JsString::from({})",
            value.cloned_value().delimited()
        )),
        TextStep::OfException => value.postfix(".to_string()"),
    }
}
