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

use smelt_hir::{Absence, IntWidth, Type, TypeId};

use super::super::FunctionEmitter;
use super::super::python_value::PythonStep;
use super::super::render_scope::RenderScope;
use super::super::union_step::UnionStep;
use super::container_step::ContainerStep;
use super::optional_step::OptionalStep;
use super::record_step::RecordStep;
use crate::EmitError;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use crate::type_substitution::TypeSubstitution;

/// How a value of one type becomes one of another.
#[derive(Clone, Debug, PartialEq)]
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
    /// A member of an `IntEnum` or a `StrEnum` as the number or text it also is.
    Member,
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
    /// As the erased value.
    Erase,
    /// Out of the erased value.
    Recover,
    /// The absent value it always is, as the target holds it.
    Absent(Absence),
    /// Into a class of the runtime that has a constructor for it.
    Host(HostStep),
    /// Between two containers.
    Container(ContainerStep),
    /// Into, out of or between values that may be absent.
    Optional(OptionalStep),
    /// Into or out of a union with an enum.
    Union(UnionStep),
    /// An instance of a class that extends a built-in container, as the
    /// container it holds.
    HeldContainer,
    /// An instance of a user's exception class as the exception that is it.
    Exception,
    /// Between a function and a function, a record that can be called, or the
    /// record of its properties.
    Callable(CallableStep),
    /// Between two records, two dictionaries, or one and the other.
    Record(RecordStep),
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
    /// The text of a union of string literals.
    OfVariant {
        /// Whether the text is a JavaScript string.
        js: bool,
    },
    /// A text the program proved to be of the union with this number, as its enum.
    ToVariant(u32),
    /// The enum of a union as that of another one, which has the text it is.
    OfOther {
        /// The union it is of.
        from: u32,
        /// The other one.
        into: u32,
    },
}

/// A value as an object of the runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum HostStep {
    /// Text as the regular expression with that source.
    RegExpOfText,
    /// A record, a list of pairs or another header list as `Headers`.
    HeaderList,
    /// A regular expression match as the list of its numbered groups.
    MatchGroups,
    /// A value of a runtime class through its own erasure, at a type read off
    /// an erased object.
    ErasedObject,
}

/// A function, or an object that can be called, as another value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum CallableStep {
    /// The function itself, whose handle may be borrowed.
    Handle,
    /// A function at a record that can be called.
    Interface,
    /// A function at a type that is none: the record of its properties.
    Properties,
    /// The function an object is called through, at a function type.
    Slot,
    /// A function called through another function type.
    Adapted,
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
        if self.is_member_at_value(source, target) {
            return Ok(Conversion::Member);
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
        // `number | T` and `T | number` are two spellings of one enum.
        let arms = self.concrete_union_members(source);
        if source != target && arms.is_some() && arms == self.concrete_union_members(target) {
            return Ok(Conversion::Same);
        }
        if self.enters_as_container(source, target) {
            return Ok(Conversion::HeldContainer);
        }
        if self.is_user_exception(source) && self.is_py_exception_type(target) {
            return Ok(Conversion::Exception);
        }
        if let Some(step) = self.union_step(source, target, scope)? {
            return Ok(Conversion::Union(step));
        }
        self.convert_past_unions(source, target, scope)
    }

    /// [`Self::convert`] of a pair that no arm of a union decides.
    ///
    /// # Errors
    /// As [`Self::convert`].
    pub(super) fn convert_past_unions(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Conversion, EmitError> {
        let types = &self.mir.types;
        // A typed function, or a union of them whose arms take different
        // arguments, at the variadic erased signature: its own erasure builds
        // the variadic callable.
        if let Some(Type::Function(function)) = types.get(target)
            && self.is_erased_unknown_rest_function(function)
        {
            // One that takes the same arguments and fails answers a `Result`,
            // which the erased handle does not.
            let is_typed = matches!(types.get(source), Some(Type::Function(from))
                if !self.is_erased_unknown_rest_function(from)
                    || from.may_throw && !function.may_throw);
            if is_typed || self.concrete_union_members(source).is_some() {
                return Ok(Conversion::ThroughErased);
            }
        }
        if matches!(types.get(source), Some(Type::Function(_)))
            && self.is_callable_interface(target)?
        {
            return Ok(Conversion::Callable(CallableStep::Interface));
        }
        let is_function = matches!(types.get(target), Some(Type::Function(_)));
        if source == target && !is_function && !self.call_rebinds(source, scope) {
            return Ok(Conversion::Same);
        }
        if self.is_one_keyed_container(source, target, scope)?
            || self.is_one_tuple(source, target, scope)?
        {
            return Ok(Conversion::Same);
        }
        if let Some(conversion) = self.error_step(source, target) {
            return Ok(conversion);
        }
        if let Some(layers) = self.layers_over_own_value(source, target) {
            return Ok(Conversion::Present { layers });
        }
        if let Some(step) = self.number_step(source, target) {
            return Ok(Conversion::Number(step));
        }
        if let Some(step) = self.text_step(source, target) {
            return Ok(Conversion::Text(step));
        }
        if self.is_seen_as_match_array(source, target)? {
            return Ok(Conversion::Host(HostStep::MatchGroups));
        }
        if self.host_value_reads_erased(source, target) {
            return Ok(Conversion::Host(HostStep::ErasedObject));
        }
        if crate::emitter::keyed_record::is_own_dictionary(self.mir, self.context, source, target) {
            return Ok(Conversion::Record(RecordStep::OwnDictionary));
        }
        if self.record_reads_as_dict(source, target) {
            // Which properties a dictionary shows, and in which order, the erased
            // object of the record knows.
            return Ok(if self.is_map_viewed(source, target) {
                Conversion::Record(RecordStep::MapView)
            } else {
                Conversion::ThroughErased
            });
        }
        if source == target && is_function {
            return Ok(Conversion::Callable(CallableStep::Handle));
        }
        // Two spellings of one Rust type, as a type that names itself and its
        // expansion are, or a callee's erased `T` and an `unknown`. The value is
        // written with this function's type parameters, the slot with those of
        // its own signature.
        let from_function = matches!(types.get(source), Some(Type::Function(_)));
        let is_one_callable = is_function
            && from_function
            && self.without_erasure_records(|| {
                Ok::<_, EmitError>(
                    self.rendered_type(source)?
                        == self.rust_type(target, false, &scope.substitution())?,
                )
            })?;
        if is_function && from_function {
            return Ok(Conversion::Callable(if is_one_callable {
                CallableStep::Handle
            } else {
                CallableStep::Adapted
            }));
        }
        // An object whose call answers one like it (`interface Curried { (a: A):
        // Curried }`) is converted inside its own conversion.
        if is_function
            && self.callable_interface_call_field_ty(source).is_some()
            && !self.is_type_expanding(source, target)
        {
            return Ok(Conversion::Callable(CallableStep::Slot));
        }
        if let Some(step) = self.dict_view_step(source, target, scope) {
            return Ok(Conversion::Container(step));
        }
        if let Some(step) = self.record_step(source, target, scope)? {
            return Ok(Conversion::Record(step));
        }
        self.convert_past_records(source, target, scope)
    }

    /// [`Self::convert`] of a pair that the rules of records are not about.
    ///
    /// # Errors
    /// As [`Self::convert`].
    fn convert_past_records(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Conversion, EmitError> {
        let types = &self.mir.types;
        if let Some(step) = self.same_container_step(source, target, scope)? {
            return Ok(Conversion::Container(step));
        }
        // A Rust generic has no tag to look at: what it holds is asked of its
        // erasure.
        let is_generic = self.is_lifted_type_param(source);
        let recovered = if is_generic {
            Conversion::ThroughErased
        } else {
            Conversion::Recover
        };
        // A type parameter is erased only where the slot cannot spell it, the
        // same question every part of a container asks. A typed value is erased as
        // the object it is: `out as T` is the `out` that was put in a list before.
        if matches!(types.get(target), Some(Type::TypeParam { name }) if scope.spells(*name)) {
            return Ok(if self.is_the_erased_value(source) {
                Conversion::Recover
            } else {
                Conversion::ThroughErased
            });
        }
        // A slot of type `never` is stored erased: `(fn as any)("text")` for an
        // `fn: (value: never) => string` hands it a string.
        if self.is_erased_slot_type(target) || types.get(target) == Some(&Type::Never) {
            return Ok(if self.is_the_erased_value(source) {
                Conversion::Same
            } else {
                Conversion::Erase
            });
        }
        // A `never` is a value all the same when the program is wrong about it,
        // and is stored as the erased one.
        let is_optional = matches!(types.get(target), Some(Type::Optional(..)));
        if (self.is_erased_slot_type(source) || types.get(source) == Some(&Type::Never))
            && !(is_generic && is_optional)
        {
            return Ok(recovered);
        }
        // A slot that can hold any `T` has it
        // as present; one of another type takes what its erasure holds.
        let (payload, ..) = smelt_hir::type_normalize::peel_optional(types, target);
        if is_generic && is_optional && source != payload {
            let holds_any =
                self.has_dynamic_shape(payload) || self.concrete_union_members(payload).is_some();
            return Ok(if holds_any {
                Conversion::Optional(OptionalStep::PresentConverted)
            } else {
                Conversion::ThroughErased
            });
        }
        if let Some(arms) = self.concrete_union_members(source) {
            // A union with an absent arm has no enum: one that has is present
            // in an optional, and only what the optional holds is converted.
            // But the `T` of a `T | D` may be `null` where the two are given.
            let may_be_absent = arms
                .iter()
                .any(|arm| matches!(types.get(*arm), Some(Type::TypeParam { .. })));
            return Ok(if is_optional && !may_be_absent {
                Conversion::Optional(OptionalStep::PresentConverted)
            } else {
                Conversion::ThroughErased
            });
        }
        if let Some(absence) = types.get(source).and_then(Type::bare_absence) {
            return Ok(Conversion::Absent(absence));
        }
        // What an optional slot holds decides: a function in a `(() => void) |
        // null | undefined` slot is present in every layer.
        if matches!(types.get(source), Some(Type::Function(_)))
            && !matches!(
                types.get(payload),
                Some(Type::Function(_) | Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
            )
            && !self.is_erased_class_type(payload)
        {
            return Ok(Conversion::Callable(CallableStep::Properties));
        }
        let is_text = |ty| types.get(ty).is_some_and(Type::is_text);
        if is_text(source)
            && matches!(types.get(target), Some(Type::Class { name, .. })
                if self.is_regexp_class_symbol(*name)?)
        {
            return Ok(Conversion::Host(HostStep::RegExpOfText));
        }
        // What the spec calls a `HeadersInit`: the constructor and every init
        // dictionary convert it the same way.
        if self.is_headers_class_type(target)? && self.is_headers_init_type(source)? {
            return Ok(Conversion::Host(HostStep::HeaderList));
        }
        if let Some(step) = self.optional_step(source, target, scope)? {
            return Ok(if step == OptionalStep::Same {
                Conversion::Same
            } else {
                Conversion::Optional(step)
            });
        }
        if let Some(step) = self.cross_container_step(source, target, scope)? {
            return Ok(Conversion::Container(step));
        }
        // A value asked for as text is its string conversion, as one at `bool`
        // is its truthiness. TypeScript lets a `never` get here: the rest of a
        // function that returned for every kind its parameter has.
        let has_no_text = matches!(
            types.get(source),
            Some(
                Type::Class { .. }
                    | Type::List(_)
                    | Type::Set(_)
                    | Type::Dict(..)
                    | Type::JsMap(..)
                    | Type::Tuple(_)
            )
        );
        // A value that no arm of a union takes by its type is asked what it is.
        let has_no_arm = source != target && self.concrete_union_members(target).is_some();
        if self.builtin_value_at_record(source, target)
            || is_text(target) && has_no_text
            || has_no_arm
        {
            return Ok(Conversion::ThroughErased);
        }
        Ok(Conversion::Same)
    }

    /// Between an error and a class, an object type or a dictionary. The value of
    /// an error is the object it is everywhere else, an instance of a class of the
    /// program among them, so it is asked of that object. `None` when neither type
    /// is an error, or the other one is no object with properties.
    pub(super) fn error_step(&self, source: TypeId, target: TypeId) -> Option<Conversion> {
        let (from, into) = (
            self.is_object_handle_type(source),
            self.is_object_handle_type(target),
        );
        if from && into {
            return Some(Conversion::Same);
        }
        let other = match (from, into) {
            (true, false) => target,
            (false, true) => source,
            _ => return None,
        };
        let has_properties = matches!(
            self.mir.types.get(other),
            Some(Type::Class { .. } | Type::Dict(..))
        );
        (has_properties && !self.is_erased_class_type(other)).then_some(Conversion::ThroughErased)
    }

    /// Whether `source` is a handle on an object that may also be a value of `target`, a
    /// class, an object type or a dictionary.
    pub(in crate::emitter) fn object_may_be(&self, source: TypeId, target: TypeId) -> bool {
        self.is_object_handle_type(source)
            && self.error_step(source, target) == Some(Conversion::ThroughErased)
    }

    /// Whether `source` and `target` are two sets or two maps of one Rust type,
    /// as those of an erased `T` and of `unknown` are: one is the other, and
    /// building it again would make a second object.
    fn is_one_keyed_container(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<bool, EmitError> {
        let types = &self.mir.types;
        let is_keyed = matches!(
            (types.get(source), types.get(target)),
            (Some(Type::Set(_)), Some(Type::Set(_)))
                | (Some(Type::JsMap(..)), Some(Type::JsMap(..)))
        );
        if !is_keyed {
            return Ok(false);
        }
        self.without_erasure_records(|| {
            let from = self.rust_type(source, false, &self.render_scope().substitution())?;
            let to = self.rust_type(target, false, &scope.substitution())?;
            Ok(from == to)
        })
    }

    /// Whether a value of type `ty` is erased wherever its name cannot be
    /// spelled: `unknown`, a type parameter, a union without an enum, or a
    /// class the runtime keeps erased.
    fn is_erased_slot_type(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) && self.concrete_union_members(ty).is_none()
            || self.is_erased_class_type(ty)
    }

    /// Whether a value of type `ty` is stored as the erased value in every
    /// scope, so that erasing it is nothing. A `Date` is not, whose identity
    /// the erasure keeps.
    fn is_the_erased_value(&self, ty: TypeId) -> bool {
        let is_date = |name| {
            matches!(
                self.stdlib_class_of_symbol(name),
                Ok(Some(smelt_stdlib::StdlibClass::Date))
            )
        };
        !self.keeps_python_kind(ty)
            && match self.mir.types.get(ty) {
                Some(Type::IndexedAccess { .. }) => true,
                Some(Type::TypeParam { .. }) => false,
                Some(Type::Class { name, .. }) if is_date(*name) => false,
                _ => self.is_erased_slot_type(ty),
            }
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

    /// The conversion decided for the two types `decided`, written for the two
    /// types `ends`, for the unit tests: only a contradiction makes them differ.
    #[cfg(test)]
    pub(crate) fn decision_written_for(
        &self,
        decided: (TypeId, TypeId),
        ends: (TypeId, TypeId),
    ) -> Result<String, EmitError> {
        let scope = self.render_scope();
        let conversion = self.convert(decided.0, decided.1, &scope)?;
        self.write_conversion(conversion, &RustExpr::path("smelt_given"), ends, &scope)
            .map(RustExpr::into_string)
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

    /// Whether `source` is an `Enum` whose members are also values of `target`.
    fn is_member_at_value(&self, source: TypeId, target: TypeId) -> bool {
        let Some(Type::Class { name, .. }) = self.mir.types.get(source) else {
            return false;
        };
        let data = self
            .mir
            .class_named(*name)
            .and_then(crate::int_enums::enum_data);
        matches!(
            (data, self.mir.types.get(target)),
            (
                Some(smelt_hir::PyEnumData::Int),
                Some(Type::PyInt | Type::Float)
            ) | (Some(smelt_hir::PyEnumData::Str), Some(Type::PyStr))
        )
    }

    /// `value`, a member of the `Enum` `source`, in a slot of type `target`: still
    /// that member in one for an `int`, its number or text in any other.
    ///
    /// # Errors
    /// For a type whose values are no members of an `Enum`.
    pub(in crate::emitter) fn member_at_value(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if self.mir.types.get(target) == Some(&Type::PyInt)
            && self.context.demand().has(Need::IntMembers)
        {
            let object = Self::into_python_value(value);
            return Ok(RustExpr::chain(format!(
                "SmeltPyInt::of_member(&{})",
                object.tight()
            )));
        }
        let held =
            crate::int_enums::held_value_text(self.mir, self.context, source, "smelt_member")
                .ok_or_else(|| EmitError::new("internal: a member has a value"))?;
        let read = if self.mir.types.get(target) == Some(&Type::Float) {
            "to_f64_lossy"
        } else {
            "clone"
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_member = {}; let smelt_held = {held}.{read}(); smelt_held }}",
            value.delimited()
        )))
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
    pub(super) fn text_step(&self, source: TypeId, target: TypeId) -> Option<TextStep> {
        let types = &self.mir.types;
        match (types.get(source)?, types.get(target)?) {
            (Type::String, Type::PyStr) => Some(TextStep::JsToPython),
            (Type::PyStr, Type::String) => Some(TextStep::PythonToJs),
            (Type::Variants(_), Type::String) => Some(TextStep::OfVariant { js: true }),
            (Type::Variants(_), Type::PyStr) => Some(TextStep::OfVariant { js: false }),
            (Type::String | Type::PyStr, Type::Variants(union)) => {
                Some(TextStep::ToVariant(*union))
            }
            (Type::Variants(from), Type::Variants(into)) if from != into => {
                Some(TextStep::OfOther {
                    from: *from,
                    into: *into,
                })
            }
            (_, Type::PyStr)
                if self.is_py_exception_type(source) || self.is_py_exception_args_type(source) =>
            {
                Some(TextStep::OfException)
            }
            _ => None,
        }
    }

    /// The layers of `Option` that `target` puts around `source`, a type
    /// parameter the function declares or a union with an enum: a value of
    /// either is present in every one. It is no erased value, so it has no tag
    /// to look at.
    fn layers_over_own_value(&self, source: TypeId, target: TypeId) -> Option<u8> {
        let types = &self.mir.types;
        if !matches!(types.get(target), Some(Type::Optional(..))) {
            return None;
        }
        let (base, undefined, null) = smelt_hir::type_normalize::peel_optional(types, target);
        let is_own_value = if matches!(types.get(source), Some(Type::TypeParam { .. })) {
            // Asked without recording an erasure: only what is written is one.
            let names = self.current_function_type_params();
            let erased = self.erased_at(source, &TypeSubstitution::lexical(&names));
            base == source && matches!(erased, Ok(None))
        } else {
            let arms = self.concrete_union_members(source);
            arms.is_some() && arms == self.concrete_union_members(base)
        };
        is_own_value.then_some(if undefined && null { 2 } else { 1 })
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
                    "SmeltToPropKey::smelt_to_prop_key({})",
                    named.looked_at().delimited()
                )))
            }
            Conversion::KeyOfUnion => self.key_of_union(value, source),
            Conversion::PyInt(step) => Ok(write_py_int(step, value)),
            Conversion::Member => self.member_at_value(value, source, target),
            Conversion::Python(step) => self.write_python_step(step, value, ends, scope),
            Conversion::Truth => self.value_truthy_expr(value, source),
            Conversion::Number(step) => Ok(write_number(step, value)),
            Conversion::Text(step) => self.write_text_step(step, value),
            Conversion::Present { layers } => {
                let text = value.cloned_value().delimited().to_owned();
                Ok(RustExpr::chain(
                    (0..layers).fold(text, |inner, _| format!("Some({inner})")),
                ))
            }
            Conversion::ThroughErased => {
                // A union is looked at, so the place it is in keeps it.
                let erased = if self.concrete_union_members(source).is_some() {
                    self.erased_to_inspect(value, source)?
                } else {
                    self.erase_rendered(value, source)?
                };
                self.extract_rendered(&erased, target, scope)
            }
            Conversion::Erase => self.erase_rendered(value, source),
            Conversion::Recover => self.extract_rendered(value, target, scope),
            Conversion::Absent(absence) => {
                let absent = self.absent_value_at(target, absence)?;
                // A call that answers nothing still runs.
                let only_reads =
                    value.is_unit() || value.is_trivial_place() || value.has_clone_tail();
                Ok(if only_reads {
                    absent
                } else {
                    RustExpr::atom(format!(
                        "{{ let _ = {}; {} }}",
                        value.delimited(),
                        absent.delimited()
                    ))
                })
            }
            Conversion::Host(step) => self.write_host_step(step, value, ends, scope),
            Conversion::Container(step) => self.write_container_step(step, value, ends, scope),
            Conversion::Optional(step) => self.write_optional_step(step, value, ends, scope),
            // Each holds the other again in its arms.
            Conversion::Union(step)
                if [source, target].map(|end| self.mir.types.is_part_of_itself(end))
                    == [true, true] =>
            {
                self.hoisted_conversion(&value.cloned_value(), ends, |held, module| {
                    self.write_union_step(&step, held, ends, module)
                })
            }
            Conversion::Union(step) => self.write_union_step(&step, value, ends, scope),
            Conversion::HeldContainer => self
                .container_from_instance(value, ends, scope)?
                .ok_or_else(|| EmitError::new("internal: the instance holds no container")),
            Conversion::Exception => Ok(super::super::py_exception::exception_of_instance(value)),
            Conversion::Callable(step) => self.write_callable_step(step, value, ends, scope),
            Conversion::Record(step) => self.write_record_step(step, value, ends, scope),
        }
    }

    /// Write a conversion of text.
    fn write_text_step(&self, step: TextStep, value: &RustExpr) -> Result<RustExpr, EmitError> {
        let names = self.context.names();
        Ok(match step {
            TextStep::JsToPython => value.cloned_value().postfix(".to_string_lossy()"),
            TextStep::PythonToJs => RustExpr::atom(format!(
                "JsString::from({})",
                value.cloned_value().delimited()
            )),
            TextStep::OfException => value.postfix(".to_string()"),
            TextStep::OfVariant { js: true } => value.postfix(".text()"),
            TextStep::OfVariant { js: false } => value.postfix(".to_string()"),
            TextStep::ToVariant(union) => RustExpr::chain(format!(
                "{}::of_text({})",
                names.variants(union)?.name,
                value.looked_at().delimited()
            )),
            TextStep::OfOther { from, into } => {
                let arms = names.variants(from)?.as_other(names.variants(into)?);
                RustExpr::atom(format!("match {} {{ {arms} }}", value.delimited()))
            }
        })
    }

    /// Write a function, or an object that can be called, as another value.
    fn write_callable_step(
        &self,
        step: CallableStep,
        value: &RustExpr,
        ends: (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (source, target) = ends;
        let undecided = || EmitError::new(format!("internal: {step:?} is of another type"));
        match step {
            CallableStep::Handle if value.is_borrowed_callback() => {
                self.borrowed_function_handle_expr(value, target)
            }
            CallableStep::Handle => Ok(value.cloned_value()),
            CallableStep::Interface => self
                .callable_interface_from_function_expr(None, value, ends, scope)?
                .ok_or_else(undecided),
            CallableStep::Properties => {
                let function = super::function_name::FunctionValue::Text(value);
                match self.function_record_expr(function, source, target)? {
                    Some(record) => Ok(record),
                    None => self.default_value(target),
                }
            }
            CallableStep::Slot => self
                .callable_object_call_slot_expr(value, source, target, scope)?
                .ok_or_else(undecided),
            CallableStep::Adapted => self.adapted_function(value, ends, scope),
        }
    }

    /// Write a value as an object of the runtime.
    fn write_host_step(
        &self,
        step: HostStep,
        value: &RustExpr,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        match step {
            HostStep::RegExpOfText => Ok(RustExpr::atom(format!(
                "SmeltRegExp::new({}, String::new())",
                value.delimited()
            ))),
            HostStep::HeaderList => self.headers_conversion_expr(value, source),
            HostStep::MatchGroups => self.match_array_view_expr(value, target, scope),
            HostStep::ErasedObject => {
                let erased = RustExpr::atom(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "({}).into_smelt_unknown()",
                        value.cloned_value().delimited()
                    ),
                ));
                let unknown = self.type_id(Type::Unknown)?;
                self.rendered_at_type(&erased, unknown, target, scope)
            }
        }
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
