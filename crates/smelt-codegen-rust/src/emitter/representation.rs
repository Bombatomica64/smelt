//! How a value of a type is stored, decided before anything is written.
//!
//! [`FunctionEmitter::representation`] is the one place that decides it, for a
//! type and the scope it is read in. `rust_type` spells the answer; a conversion
//! ([`super::coercion`]) and an operator read it. None of them decides again from
//! the text of a type, so the declaration of a slot, the values put into it and
//! the operators on it agree.
//!
//! A [`Representation`] says one layer. What a container holds is a type of its
//! own, read in the same scope: a list of a type parameter is
//! `List(T)` whether `T` is a Rust generic there or the erased value.
//!
//! The scope is a [`TypeSubstitution`]: which type parameters the Rust item
//! being written can name, and what the call being written binds the callee's
//! to. A value position owns its scope as a
//! [`RenderScope`](super::render_scope::RenderScope), which lends one.

use smelt_hir::{Absence, ErasureReason, FunctionType, Symbol, Type, TypeId};
use smelt_stdlib::StdlibClass;

use super::FunctionEmitter;
use crate::EmitError;
use crate::type_substitution::{Resolved, TypeSubstitution};

/// How a value of one type is stored, one layer deep.
#[derive(Clone, Copy, Debug)]
pub(in crate::emitter) enum Representation<'mir> {
    /// A Rust type with nothing of the program's in it: a number, a string, an
    /// absent value, a class of the runtime.
    Native(&'static str),
    /// A Python value of no static type.
    PythonValue,
    /// The erased value, and why.
    Erased(Erased),
    /// The enum of the union of string literals with this number.
    Variants(u32),
    /// A type parameter the Rust item declares.
    Generic(Symbol),
    /// The type the call being written binds the callee's `param` to. Its own
    /// type parameters are the caller's, so it is read in the caller's scope.
    Bound {
        /// The callee's type parameter.
        param: Symbol,
        /// The caller's type.
        ty: TypeId,
    },
    /// The type a class gives a type parameter of the base this body is
    /// inherited from.
    Inherited(TypeId),
    /// The enum generated for this union.
    Enum(TypeId),
    /// A class or interface the program declares.
    Record {
        /// Its name.
        name: Symbol,
        /// Its type arguments, as written.
        args: &'mir [TypeId],
    },
    /// A container of Python's `collections`.
    Collection {
        /// The runtime type.
        container: &'static str,
        /// Its type arguments.
        args: &'mir [TypeId],
    },
    /// A list of this element.
    List(TypeId),
    /// A set of this member.
    Set(TypeId),
    /// An object or a dictionary read by key.
    Dict {
        /// What stores the entries.
        storage: DictStorage,
        /// The type of a key.
        key: TypeId,
        /// The type of a value.
        value: TypeId,
    },
    /// A JavaScript `Map`.
    Map {
        /// The type of a key.
        key: TypeId,
        /// The type of a value.
        value: TypeId,
    },
    /// A tuple of these parts.
    Tuple(&'mir [TypeId]),
    /// An `Option` of this payload.
    Optional(TypeId),
    /// The callable that takes and gives erased values.
    ErasedCallable,
    /// A typed callable.
    Callable(&'mir FunctionType),
    /// A promise of this value.
    Future(TypeId),
    /// A generator.
    Generator {
        /// Whether it is asynchronous.
        is_async: bool,
        /// What it yields.
        yield_ty: TypeId,
        /// What it completes with.
        return_ty: TypeId,
        /// What it is sent.
        next_ty: TypeId,
    },
    /// One step of a generator.
    GeneratorStep {
        /// What it yields.
        yield_ty: TypeId,
        /// What it completes with.
        return_ty: TypeId,
    },
}

/// Why a type is stored as the erased value.
#[derive(Clone, Copy, Debug)]
pub(in crate::emitter) enum Erased {
    /// The source or the frontend says so.
    Unknown,
    /// A type parameter that nothing in scope names.
    Parameter(Symbol),
    /// A union of this many arms with no enum.
    Union(usize),
    /// A class the program does not declare and the runtime does not model.
    Class(Symbol),
    /// A type that exists only for the checker. The frontend evaluates it per
    /// call and erases it everywhere else, so one that got here is recorded.
    TypeLevel,
    /// A value that never exists.
    Never,
}

/// What stores the entries of a dictionary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum DictStorage {
    /// A JavaScript object keyed by strings.
    Record,
    /// A JavaScript object keyed by property keys.
    PropertyKeyed,
    /// Entries found by the equality of a JavaScript `Map`.
    KeyMap,
    /// Entries in insertion order, found by hash.
    IndexMap,
}

/// The type the runtime stores a value of `class` as, for a class with no type
/// arguments.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a class with type arguments, or none of the runtime's, is stored as something else"
)]
const fn host_type(class: StdlibClass) -> Option<&'static str> {
    Some(match class {
        StdlibClass::RegExp => "SmeltRegExp",
        StdlibClass::Headers => "SmeltHeaders",
        StdlibClass::PyException => "SmeltPyException",
        StdlibClass::PyExceptionArgs => "SmeltPyExceptionArgs",
        StdlibClass::PyExceptionValue => "SmeltPyExceptionArg",
        StdlibClass::PyExceptionClass => "SmeltPyExceptionClass",
        StdlibClass::PyExceptionContext => "SmeltPyExceptionContext",
        StdlibClass::PyTraceback => "SmeltPyTraceback",
        StdlibClass::PyLibrary(library) => library.row().rust,
        StdlibClass::UrlSearchParams => "SmeltUrlSearchParams",
        StdlibClass::Url => "SmeltUrl",
        // One type for every error class: the value says which it is.
        StdlibClass::Error => "SmeltError",
        StdlibClass::AbortController => "SmeltAbortController",
        StdlibClass::AbortSignal => "SmeltAbortSignal",
        StdlibClass::FormData => "SmeltFormData",
        StdlibClass::Response => "SmeltResponse",
        // The modeled `ReadableStream` is the generated body handle and
        // nothing else.
        StdlibClass::ReadableStream => "SmeltBody",
        StdlibClass::TextEncoder => "SmeltTextEncoder",
        StdlibClass::TextDecoder => "SmeltTextDecoder",
        StdlibClass::DateTimeFormat => "SmeltDateFormat",
        StdlibClass::NodeHash => "SmeltHash",
        // The whole typed-array family is one Rust type: the element kind is a
        // field of the value, not part of its static identity.
        StdlibClass::TypedArray => "SmeltTypedArray",
        StdlibClass::ArrayBuffer => "SmeltArrayBuffer",
        // Its own type, not a twelfth kind: its element width is an argument
        // of each accessor.
        StdlibClass::DataView => "SmeltDataView",
        StdlibClass::CryptoKey => "SmeltCryptoKey",
        StdlibClass::HostConstructor => "SmeltHostConstructor",
        // A shared, mutable time value (`smelt-runtime`'s `date.rs`).
        StdlibClass::Date => "SmeltDate",
        // A file is a blob whose name is present.
        StdlibClass::Blob | StdlibClass::File => "SmeltBlob",
        StdlibClass::Request => "SmeltRequest",
        StdlibClass::EventEmitter => "SmeltEventEmitter",
        StdlibClass::HttpServer => "SmeltHttpServer",
        StdlibClass::IncomingMessage => "SmeltIncomingMessage",
        StdlibClass::ServerResponse => "SmeltServerResponse",
        StdlibClass::SqliteDatabase => "SmeltSqliteDatabase",
        StdlibClass::SqliteStatement => "SmeltSqliteStatement",
        _ => return None,
    })
}

impl<'emit> FunctionEmitter<'emit> {
    /// Whether a value of type `ty` is the callable that takes and gives erased
    /// values.
    pub(in crate::emitter) fn is_erased_callable(&self, ty: TypeId) -> Result<bool, EmitError> {
        let names = self.current_function_type_params();
        Ok(matches!(
            self.representation(ty, &TypeSubstitution::lexical(&names))?,
            Representation::ErasedCallable
        ))
    }

    /// Whether a value of type `ty` is a handle on a typed callable, the only one
    /// whose allocation can carry an identity, a length and a name.
    pub(in crate::emitter) fn is_callable_handle(&self, ty: TypeId) -> Result<bool, EmitError> {
        let names = self.current_function_type_params();
        Ok(matches!(
            self.representation(ty, &TypeSubstitution::lexical(&names))?,
            Representation::Callable(_)
        ))
    }

    /// How a value of type `ty` is stored where `scope` is what can be named.
    ///
    /// # Errors
    /// A type the program does not have, or a type parameter the call being
    /// written should have bound.
    pub(in crate::emitter) fn representation(
        &self,
        ty: TypeId,
        scope: &TypeSubstitution<'_>,
    ) -> Result<Representation<'emit>, EmitError> {
        let mir = self.mir;
        let kind = mir
            .types
            .get(ty)
            .ok_or_else(|| EmitError::new("MIR references an unknown type"))?;
        Ok(match kind {
            // A mapped type is stored as its base.
            Type::Mapped(base) => return self.representation(*base, scope),
            Type::Bool => Representation::Native("bool"),
            Type::Int => Representation::Native("i64"),
            Type::PyInt => Representation::Native(crate::py_int::PY_INT_TYPE),
            Type::FixedInt(width) => Representation::Native(width.rust_name()),
            Type::BigInt => Representation::Native(crate::bigint_prelude::BIGINT_TYPE),
            Type::Float => Representation::Native("f64"),
            Type::String => Representation::Native("JsString"),
            Type::PyStr => Representation::Native("String"),
            Type::Variants(union) => Representation::Variants(*union),
            Type::Symbol => Representation::Native("SmeltSymbol"),
            Type::PropKey => Representation::Native("SmeltPropKey"),
            // Two Rust unit types, so a generic instantiated at either one
            // still erases, prints and compares its value as Node does.
            Type::None(Absence::Undefined) => Representation::Native("()"),
            Type::None(Absence::Null | Absence::Declined) => Representation::Native("JsNull"),
            Type::PyValue => Representation::PythonValue,
            Type::Unknown => Representation::Erased(Erased::Unknown),
            Type::IndexedAccess { .. } => Representation::Erased(Erased::TypeLevel),
            Type::Never => Representation::Erased(Erased::Never),
            Type::TypeParam { name } => self.parameter_representation(*name, scope)?,
            Type::Class { name, args } => self.class_representation(*name, args)?,
            Type::List(item) => Representation::List(*item),
            Type::Set(item) => Representation::Set(*item),
            Type::Dict(key, value) => Representation::Dict {
                storage: self.dict_storage(*key),
                key: *key,
                value: *value,
            },
            Type::JsMap(key, value) => Representation::Map {
                key: *key,
                value: *value,
            },
            Type::Tuple(items) => Representation::Tuple(items),
            Type::Optional(item, absence) => {
                Representation::Optional(self.optional_payload(*item, *absence))
            }
            Type::Union(_) if self.concrete_union_members(ty).is_some() => Representation::Enum(ty),
            Type::Union(arms) => Representation::Erased(Erased::Union(arms.len())),
            Type::Function(function)
                if self.is_erased_unknown_rest_function(function) && !function.may_throw =>
            {
                Representation::ErasedCallable
            }
            Type::Function(function) => Representation::Callable(function),
            Type::Future(item) => Representation::Future(*item),
            Type::Generator {
                is_async,
                yield_ty,
                return_ty,
                next_ty,
            } => Representation::Generator {
                is_async: *is_async,
                yield_ty: *yield_ty,
                return_ty: *return_ty,
                next_ty: *next_ty,
            },
            Type::GeneratorResult {
                yield_ty,
                return_ty,
            } => Representation::GeneratorStep {
                yield_ty: *yield_ty,
                return_ty: *return_ty,
            },
        })
    }

    /// The representation of the type parameter `name`.
    fn parameter_representation(
        &self,
        name: Symbol,
        scope: &TypeSubstitution<'_>,
    ) -> Result<Representation<'emit>, EmitError> {
        // The bindings of a call are about the callee's own parameters, never
        // about a base this body is inherited from.
        if !scope.has_bindings()
            && let Some(bound) = self.inherited_bound(name)
        {
            return Ok(Representation::Inherited(bound));
        }
        Ok(match scope.resolve(name)? {
            Resolved::Spelled(param) => Representation::Generic(param),
            Resolved::Substituted(ty) => Representation::Bound { param: name, ty },
            Resolved::Erased => Representation::Erased(Erased::Parameter(name)),
        })
    }

    /// The representation of the class or interface `name` at `args`.
    fn class_representation(
        &self,
        name: Symbol,
        args: &'emit [TypeId],
    ) -> Result<Representation<'emit>, EmitError> {
        // The value of a match and its groups are two classes of one type.
        if self.is_match_class_symbol(name)? {
            return Ok(Representation::Native("SmeltMatch"));
        }
        if let Some(container) = self.py_collection_rust_name(name)? {
            // A `range` has no element type to name.
            return Ok(if args.is_empty() {
                Representation::Native(container)
            } else {
                Representation::Collection { container, args }
            });
        }
        if let Some(host) = self.stdlib_class_of_symbol(name)?.and_then(host_type) {
            // `ArgumentParser` holds the options of the program.
            if !args.is_empty() && self.is_py_library_symbol(name)? {
                return Ok(Representation::Collection {
                    container: host,
                    args,
                });
            }
            return Ok(Representation::Native(host));
        }
        Ok(
            if self.mir.has_class(name) || self.mir.has_interface(name) {
                Representation::Record { name, args }
            } else {
                Representation::Erased(Erased::Class(name))
            },
        )
    }

    /// What stores a dictionary with keys of type `key`.
    pub(in crate::emitter) fn dict_storage(&self, key: TypeId) -> DictStorage {
        if self.dict_uses_smelt_record(key) {
            DictStorage::Record
        } else if self.is_prop_key_record_key(key) {
            DictStorage::PropertyKeyed
        } else if self.dict_uses_js_key_map(key) {
            DictStorage::KeyMap
        } else {
            DictStorage::IndexMap
        }
    }

    /// Why a value of type `ty` is stored as the erased value in `scope`,
    /// whatever names the type; `None` when it has a Rust type of its own.
    pub(in crate::emitter) fn erased_at(
        &self,
        ty: TypeId,
        scope: &TypeSubstitution<'_>,
    ) -> Result<Option<Erased>, EmitError> {
        match self.representation(ty, scope)? {
            Representation::Erased(erased) => Ok(Some(erased)),
            Representation::Inherited(bound) => {
                self.with_inherited_bound(|| self.erased_at(bound, scope))
            }
            Representation::Bound { ty: bound, .. } => {
                let caller = self.current_function_type_params();
                self.erased_at(bound, &TypeSubstitution::lexical(&caller))
            }
            Representation::Native(_)
            | Representation::Variants(_)
            | Representation::PythonValue
            | Representation::Generic(_)
            | Representation::Enum(_)
            | Representation::Record { .. }
            | Representation::Collection { .. }
            | Representation::List(_)
            | Representation::Set(_)
            | Representation::Dict { .. }
            | Representation::Map { .. }
            | Representation::Tuple(_)
            | Representation::Optional(_)
            | Representation::ErasedCallable
            | Representation::Callable(_)
            | Representation::Future(_)
            | Representation::Generator { .. }
            | Representation::GeneratorStep { .. } => Ok(None),
        }
    }

    /// Record that the text of an `erased` type is written.
    pub(in crate::emitter) fn note_erased_type(
        &self,
        erased: Erased,
        scope: &TypeSubstitution<'_>,
    ) {
        let (reason, detail) = match erased {
            // The source's own, recorded where it was written.
            Erased::Unknown => return,
            Erased::Parameter(name) => {
                let detail = self.erased_generic_detail(name, scope);
                // This function's implicit parameter (`x: any`) that does not
                // lift is the `any` its annotation wrote: recorded there, under
                // the frontend's reason (`docs/design/any-as-generic.md`).
                if let Some(implicit) = self.function.type_params.iter().find(|type_param| {
                    type_param.name == name && type_param.implicit_param.is_some()
                }) {
                    self.note_erasure_at(ErasureReason::ExplicitAny, implicit.span, detail);
                    return;
                }
                (ErasureReason::ErasedGeneric, detail)
            }
            Erased::Union(arms) => (ErasureReason::ErasedUnion, format!("union of {arms} arms")),
            Erased::Class(name) => (
                ErasureReason::UnresolvedClass,
                self.symbol_name(name).unwrap_or("?").to_owned(),
            ),
            Erased::TypeLevel => (
                ErasureReason::TypeLevel,
                "unevaluated indexed access".to_owned(),
            ),
            Erased::Never => (ErasureReason::NeverValue, String::new()),
        };
        self.note_backend_erasure(reason, detail);
    }
}
