//! HIR types: the `Type` enum, `FunctionType`, and the `TypeInterner` that
//! hands out `TypeId`s for them.

use elsa::FrozenVec;
use serde::{Deserialize, Serialize};

use crate::UnknownKind;
use crate::ids::{Symbol, TypeId, id_index};
use crate::own_params::{Closed, closed};
use crate::type_walk::{Known, Late};

/// A HIR type.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Type {
    /// Boolean type.
    Bool,
    /// Integer type.
    Int,
    /// A Python `int`: an arbitrary-precision signed integer.
    ///
    /// Separate from [`Type::Int`] for the reason [`Type::PyStr`] is separate
    /// from [`Type::String`]: `Int` is the bounded machine integer (list
    /// indices, lengths, timestamps) and lowers to `i64`, while a Python `int`
    /// never overflows (`2 ** 100` is exact), so it lowers to the runtime's
    /// `SmeltPyInt` (a machine word with a `BigInt` fallback) and every
    /// operation on it keeps `CPython`'s semantics: floor `//` and `%`,
    /// correctly rounded true division into a `float`, infinite
    /// two's-complement bitwise operators. Its runtime kind is a number.
    PyInt,
    /// Floating-point type.
    Float,
    /// A JavaScript `number` proven to be an integer of a fixed Rust width.
    ///
    /// Every value of this type is exactly representable both as the Rust
    /// integer of [`IntWidth`] and as an `f64`, so converting it to a `number`
    /// context is the exact `as f64`, and printing it matches JavaScript's
    /// `Number::toString` for that value. Two producers create it: MIR range
    /// analysis (`smelt_mir::opt::IntegerRange`), which retypes a local whose
    /// every definition it proved integral and bounded, and the TypeScript
    /// frontend for Bun's `import type { int32 } from "bun"` annotation, whose
    /// every store the frontend proves. Python's integers are [`Type::PyInt`].
    FixedInt(IntWidth),
    /// A JavaScript `bigint`: an arbitrary-precision signed integer.
    ///
    /// Separate from [`Type::Int`] on purpose. `Int` is the bounded integer
    /// type (list indices, lengths, timestamps) and lowers to `i64`; a
    /// `bigint` is unbounded in JavaScript, so it lowers to Rust's
    /// `num_bigint::BigInt` and every operation on it keeps JavaScript's
    /// bigint semantics (truncating division, flooring `>>`, infinite
    /// two's-complement bitwise operators) without ever passing through `f64`.
    /// Its runtime kind is [`UnknownKind::BigInt`] (`typeof` answers
    /// `"bigint"`), never `"number"`.
    BigInt,
    /// A JavaScript `string`: a sequence of UTF-16 code units. Every index,
    /// length and ordering on it counts code units.
    String,
    /// A Python `str`: a sequence of code points, indexed by code point.
    ///
    /// Separate from [`Type::String`] because the two languages store text
    /// differently in generated Rust (`String` here, UTF-16 for JavaScript),
    /// and a mixed crate can pass one to the other. Logic that holds for any
    /// text asks [`Type::is_text`]; logic that holds for one language's
    /// strings matches its variant.
    PyStr,
    /// One of the texts of a union of string literals, by its index in the program's
    /// `variants`.
    ///
    /// No frontend makes it: a literal union is a [`Type::String`] until the finished
    /// program is known to put only these texts in the variable
    /// (`smelt_mir::literal_variants`).
    Variants(u32),
    /// A Python value of no static type: what an annotation of `Any` or
    /// `object` declares.
    ///
    /// Separate from [`Type::Unknown`], whose value (`SmeltUnknown`) is
    /// JavaScript's: Python tells an `int` from a `float`, prints `True`, and
    /// has one `None`. It lowers to the runtime's `SmeltPyValue`. The two never
    /// convert implicitly. Reading one at a declared type is an operation that
    /// can raise ([`crate::ExprKind::PyValueRead`]). Every slot of this type is
    /// erased, and counts as erased in every report.
    PyValue,
    /// A JavaScript `symbol`: a value with identity, compared by `===` and
    /// usable as a property key that never collides with a string key.
    ///
    /// Its runtime kind is [`UnknownKind::Symbol`] (`typeof` answers
    /// `"symbol"`). Python has no symbols, so only the TypeScript frontend
    /// produces it. A unique `Symbol()` and a registry `Symbol.for(d)` share
    /// this one type; which of the two a value is lives in the value.
    Symbol,
    /// A JavaScript property key after `ToPropertyKey`: a string or a symbol.
    ///
    /// The key type of a TypeScript record whose source key is not a plain
    /// string (`Record<K, V>` with a type-parameter `K`, or a key space that
    /// holds `symbol`). JavaScript converts every key it stores on an object to
    /// a property key: `r[1]` and `r['1']` name one entry and a symbol key never
    /// meets a string key. Carrying the converted key as its own type is what
    /// makes the conversion impossible to skip: codegen renders it as a runtime
    /// type that only the conversion constructs, so a raw `number` key does not
    /// type-check against the record. Never a value type a source annotation
    /// spells, and never produced by the Python frontend, whose dict keys keep
    /// their own values.
    PropKey,
    /// TypeScript `unknown`, carried as an opaque safe boundary type.
    Unknown,
    /// TypeScript `never`, the bottom type with no runtime values.
    Never,
    /// Type parameter in a generic declaration.
    TypeParam {
        /// The type parameter name.
        name: Symbol,
    },
    /// A TypeScript mapped type over a type that is not known yet:
    /// `Partial<T>`, `Required<T>`, `Readonly<T>`, `Pick<T, K>` with free
    /// keys, or a source `{ [K in keyof T]: .. }`, where `base` mentions a
    /// type parameter.
    ///
    /// Its values are `base`'s values reshaped key by key, so it is stored
    /// and rendered exactly as `base` is, and a substitution that fixes
    /// `base` reshapes it with the concrete record rules. What sets it apart
    /// is the checker's view of its kind: a mapped type is an object type
    /// with no call signatures, so a `typeof` or kind-test narrowing excludes
    /// it from the `"function"` and primitive branches, where a bare type
    /// parameter could be any kind.
    Mapped(TypeId),
    /// The type whose only value is an absent value: JavaScript's bare
    /// `undefined` (and `void`) or bare `null`, Python's `None`.
    ///
    /// The [`Absence`] says which one, because a program observes it:
    /// `console.log`, `String(x)`, `===`, `typeof` and `JSON.stringify` answer
    /// differently for `undefined` and `null`. It is part of the type for the
    /// reason it is part of [`Type::Optional`]: a value of this type carries
    /// no information at runtime, so the type is the only place left to say
    /// which absent value it is. The two lower to distinct Rust unit types
    /// (`()` for `undefined`, the runtime's `JsNull` for `null`), so a generic
    /// instantiated at either still prints and compares its value correctly.
    /// Python's `None` is [`Absence::Undefined`], its only absent value.
    None(Absence),
    /// List type.
    List(TypeId),
    /// Set type.
    Set(TypeId),
    /// Dictionary type.
    Dict(TypeId, TypeId),
    /// A JavaScript `Map`, spelled `Map<K, V>` in source.
    ///
    /// Structurally identical to [`Type::Dict`] and lowered the same way for
    /// every operation (get/set/has/entries/iteration): a `Map` and a plain
    /// object/`Record` share the internal `Dict` machinery per the frontend
    /// validation boundary. The variant exists solely to preserve the source
    /// `Map` *spelling* through interning — `Dict(String, V)` and a
    /// string-keyed `Map<String, V>` would otherwise intern to the same
    /// `TypeId` and become indistinguishable. Codegen reads this variant at the
    /// one place spelling matters: erasure to `SmeltUnknown`, where a `Map`
    /// must emit a `__smelt_map` marker object (so `isMap`/`isEqualWith` see a
    /// Map) while a `Record` stays an unmarked object. It also routes the
    /// backing container to `SmeltJsMap` so the marker round-trips.
    JsMap(TypeId, TypeId),
    /// Tuple type.
    Tuple(Vec<TypeId>),
    /// A value of the inner type, or absent.
    ///
    /// The [`Absence`] says which absent value the source type admits: a
    /// TypeScript `T | undefined` (an optional property or parameter, `find`,
    /// `Map.get`) and every Python `Optional[T]` are [`Absence::Undefined`],
    /// a TypeScript `T | null` is [`Absence::Null`]. Both lower to one Rust
    /// `Option<T>`; the tag is what printing, `===`, `typeof`, JSON and
    /// erasure read to answer `null` or `undefined` for its `None`.
    ///
    /// A type that admits both (`T | null | undefined`, `x?: T | null`) nests
    /// the two, undefined outside: `Optional(Optional(T, Null), Undefined)`,
    /// a Rust `Option<Option<T>>` (see [`crate::type_normalize::optional_of`]).
    Optional(TypeId, Absence),
    /// Union type.
    Union(Vec<TypeId>),
    /// User-defined class type.
    Class {
        /// The class name.
        name: Symbol,
        /// Type arguments.
        args: Vec<TypeId>,
    },
    /// Function type.
    Function(FunctionType),
    /// Future/promise type.
    Future(TypeId),
    /// Resumable generator with yielded, returned, and resumed values.
    Generator {
        /// Whether `.next()` resumes asynchronously.
        is_async: bool,
        /// Value produced at each suspension point.
        yield_ty: TypeId,
        /// Value produced when the generator completes.
        return_ty: TypeId,
        /// Value supplied by the caller when resuming the generator.
        next_ty: TypeId,
    },
    /// Result of one synchronous generator resume operation.
    GeneratorResult {
        /// Value type when the generator suspended.
        yield_ty: TypeId,
        /// Value type when the generator completed.
        return_ty: TypeId,
    },
    /// A TypeScript indexed access `T[K]` over a type that is not known yet,
    /// kept unevaluated: the type of the property `index` names on `object`.
    ///
    /// # Where it lives
    ///
    /// Only in the CALLER-SIDE view of a signature: the return type a
    /// TypeScript frontend keeps beside a generic function or overload
    /// (`smelt-frontend-ts`, `lowering/ty/deferred_index.rs`) so a call that
    /// binds `T` can evaluate it. `object` mentions a type parameter of that
    /// signature; `index` is a string-like type for "any key" (`T[keyof T]`)
    /// or a type parameter that the call binds (`T[K]`).
    ///
    /// # Invariant
    ///
    /// It is never the type of a value: no item signature, local, expression
    /// or MIR type holds one, because the declaration it comes from is still
    /// lowered and emitted with the access erased (reason `type-level`), and a
    /// call that cannot evaluate it keeps that erased type. Passes after the
    /// frontend therefore treat it exactly as they treat `unknown`, the type
    /// that declaration emits; the Rust backend records the erasure by reason
    /// if one ever reaches it.
    IndexedAccess {
        /// The indexed type, mentioning a type parameter of the signature.
        object: TypeId,
        /// The key type.
        index: TypeId,
    },
}

/// The direct child types of a [`Type`], in declaration order.
///
/// See [`Type::children`].
#[derive(Debug, Clone)]
pub struct TypeChildren<'a> {
    /// Children held in a list: tuple items, union arms, class arguments,
    /// function parameters.
    list: std::slice::Iter<'a, TypeId>,
    /// Children held in named slots, read after `list`.
    slots: std::array::IntoIter<Option<TypeId>, 3>,
}

impl Iterator for TypeChildren<'_> {
    type Item = TypeId;

    fn next(&mut self) -> Option<TypeId> {
        self.list
            .next()
            .copied()
            .or_else(|| self.slots.by_ref().flatten().next())
    }

    /// In one step for a child held in the list: a union has many.
    fn nth(&mut self, position: usize) -> Option<TypeId> {
        let listed = self.list.len();
        if position < listed {
            return self.list.nth(position).copied();
        }
        self.list = std::slice::Iter::default();
        self.slots.by_ref().flatten().nth(position - listed)
    }
}

impl Type {
    /// JavaScript's bare `undefined` (and `void`); Python's `None`.
    pub const UNDEFINED: Self = Self::None(Absence::Undefined);

    /// JavaScript's bare `null`.
    pub const NULL: Self = Self::None(Absence::Null);

    /// `NotImplemented` alone.
    pub const DECLINED: Self = Self::None(Absence::Declined);

    /// Whether this is the bare absent type ([`Type::None`]) of either
    /// absence: `undefined`, `null`, `void` or Python's `None`.
    #[must_use]
    pub const fn is_bare_absent(&self) -> bool {
        matches!(self, Self::None(_))
    }

    /// The absent value of a bare absent type ([`Type::None`]), `None` for
    /// any other type.
    #[must_use]
    pub const fn bare_absence(&self) -> Option<Absence> {
        if let Self::None(absence) = self {
            Some(*absence)
        } else {
            None
        }
    }

    /// Whether this is a string of either source language: a JavaScript
    /// [`Type::String`] or a Python [`Type::PyStr`].
    #[must_use]
    pub const fn is_text(&self) -> bool {
        matches!(self, Self::String | Self::PyStr)
    }

    /// The name of a type parameter.
    #[must_use]
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    pub const fn param(&self) -> Option<Symbol> {
        match self {
            Self::TypeParam { name } => Some(*name),
            _ => None,
        }
    }

    /// The direct child types of this type, in declaration order: a function's
    /// parameters then its return type, a generator's yield, return and next
    /// types.
    ///
    /// The one statement of what a type is made of. A walk says what is special
    /// about the arms it cares about and recurses through this for the rest, so
    /// a new constructor is added here once.
    #[must_use]
    pub fn children(&self) -> TypeChildren<'_> {
        type ChildParts<'a> = (&'a [TypeId], [Option<TypeId>; 3]);
        let (list, slots): ChildParts<'_> = match self {
            Self::Bool
            | Self::Int
            | Self::PyInt
            | Self::Float
            | Self::FixedInt(_)
            | Self::BigInt
            | Self::String
            | Self::Variants(_)
            | Self::PyStr
            | Self::Symbol
            | Self::PropKey
            | Self::Unknown
            | Self::PyValue
            | Self::Never
            | Self::TypeParam { .. }
            | Self::None(_) => (&[], [None; 3]),
            Self::List(item)
            | Self::Set(item)
            | Self::Optional(item, _)
            | Self::Future(item)
            | Self::Mapped(item) => (&[], [Some(*item), None, None]),
            Self::Dict(key, value) | Self::JsMap(key, value) => {
                (&[], [Some(*key), Some(*value), None])
            }
            Self::Tuple(items) | Self::Union(items) => (items, [None; 3]),
            Self::Class { args, .. } => (args, [None; 3]),
            Self::Function(function) => (&function.params, [Some(function.return_ty), None, None]),
            Self::Generator {
                yield_ty,
                return_ty,
                next_ty,
                ..
            } => (&[], [Some(*yield_ty), Some(*return_ty), Some(*next_ty)]),
            Self::GeneratorResult {
                yield_ty,
                return_ty,
            } => (&[], [Some(*yield_ty), Some(*return_ty), None]),
            Self::IndexedAccess { object, index } => (&[], [Some(*object), Some(*index), None]),
        };
        TypeChildren {
            list: list.iter(),
            slots: slots.into_iter(),
        }
    }

    /// This type with every direct child replaced by `rewrite`'s answer, in the
    /// order of [`Self::children`]; `None` as soon as `rewrite` declines one.
    pub fn try_map_children(
        &self,
        mut rewrite: impl FnMut(TypeId) -> Option<TypeId>,
    ) -> Option<Self> {
        let rewrite_all = |items: &[TypeId], rewrite: &mut dyn FnMut(TypeId) -> Option<TypeId>| {
            items
                .iter()
                .map(|item| rewrite(*item))
                .collect::<Option<Vec<_>>>()
        };
        Some(match self {
            Self::Bool
            | Self::Int
            | Self::PyInt
            | Self::Float
            | Self::FixedInt(_)
            | Self::BigInt
            | Self::String
            | Self::Variants(_)
            | Self::PyStr
            | Self::Symbol
            | Self::PropKey
            | Self::Unknown
            | Self::PyValue
            | Self::Never
            | Self::TypeParam { .. }
            | Self::None(_) => self.clone(),
            Self::List(item) => Self::List(rewrite(*item)?),
            Self::Set(item) => Self::Set(rewrite(*item)?),
            Self::Optional(item, absence) => Self::Optional(rewrite(*item)?, *absence),
            Self::Future(item) => Self::Future(rewrite(*item)?),
            Self::Mapped(base) => Self::Mapped(rewrite(*base)?),
            Self::Dict(key, value) => Self::Dict(rewrite(*key)?, rewrite(*value)?),
            Self::JsMap(key, value) => Self::JsMap(rewrite(*key)?, rewrite(*value)?),
            Self::Tuple(items) => Self::Tuple(rewrite_all(items, &mut rewrite)?),
            Self::Union(items) => Self::Union(rewrite_all(items, &mut rewrite)?),
            Self::Class { name, args } => Self::Class {
                name: *name,
                args: rewrite_all(args, &mut rewrite)?,
            },
            Self::Function(function) => Self::Function(FunctionType {
                params: rewrite_all(&function.params, &mut rewrite)?,
                return_ty: rewrite(function.return_ty)?,
                ..function.clone()
            }),
            Self::Generator {
                is_async,
                yield_ty,
                return_ty,
                next_ty,
            } => Self::Generator {
                is_async: *is_async,
                yield_ty: rewrite(*yield_ty)?,
                return_ty: rewrite(*return_ty)?,
                next_ty: rewrite(*next_ty)?,
            },
            Self::GeneratorResult {
                yield_ty,
                return_ty,
            } => Self::GeneratorResult {
                yield_ty: rewrite(*yield_ty)?,
                return_ty: rewrite(*return_ty)?,
            },
            Self::IndexedAccess { object, index } => Self::IndexedAccess {
                object: rewrite(*object)?,
                index: rewrite(*index)?,
            },
        })
    }

    /// The runtime kind every value of this type has, when the type alone
    /// fixes it.
    ///
    /// The one map from a concrete type to its JavaScript runtime category. The
    /// TypeScript frontend's `typeof` folding and narrowing and Rust codegen's
    /// static tag checks and union-arm routing all read it, so a `Map` or a
    /// generator is an object on every path. (Separate copies had drifted: two
    /// of them left `Map` out of `"object"`, so `typeof v === "object"` on a
    /// `Map<string, number> | string` folded to `false`.)
    ///
    /// Each concrete type answers with the kind its erased value carries:
    /// collections, records, class instances and generators are objects, a
    /// list or tuple is an array, a future is a promise. `None` for a type that
    /// does not fix one: `unknown`, `never`, a type parameter, a union, an
    /// optional, and `None` (which is `null` or `undefined`). Callers decide
    /// those themselves, because the answer depends on the question.
    #[must_use]
    pub const fn runtime_kind(&self) -> Option<UnknownKind> {
        match self {
            Self::Bool => Some(UnknownKind::Bool),
            Self::Int | Self::PyInt | Self::Float | Self::FixedInt(_) => Some(UnknownKind::Number),
            Self::BigInt => Some(UnknownKind::BigInt),
            Self::String | Self::Variants(_) | Self::PyStr => Some(UnknownKind::String),
            Self::Symbol => Some(UnknownKind::Symbol),
            Self::Function(_) => Some(UnknownKind::Function),
            Self::List(_) | Self::Tuple(_) => Some(UnknownKind::Array),
            Self::Dict(_, _)
            | Self::JsMap(_, _)
            | Self::Set(_)
            | Self::Class { .. }
            | Self::Generator { .. }
            | Self::GeneratorResult { .. } => Some(UnknownKind::Object),
            Self::Future(_) => Some(UnknownKind::Promise),
            // A property key is a string or a symbol, two kinds. An unevaluated
            // indexed access names a property whose type is not known yet. A
            // mapped type's run-time value has its base's kind (`Partial<number>`
            // is a number), which is not fixed either.
            Self::PropKey
            | Self::IndexedAccess { .. }
            | Self::Mapped(_)
            | Self::Unknown
            | Self::PyValue
            | Self::Never
            | Self::TypeParam { .. }
            | Self::None(_)
            | Self::Optional(..)
            | Self::Union(_) => None,
        }
    }
}

/// Which absent value a [`Type::Optional`] admits.
///
/// JavaScript has two (`null` and `undefined`) and a program observes which
/// one it holds: `String(x)`, `console.log(x)`, `x === undefined`, `typeof x`
/// and `JSON.stringify` all answer differently. The source type decides it,
/// so it is part of the type rather than of the value: both absences lower to
/// the same Rust `Option<T>`, whose `None` then means exactly one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Absence {
    /// The language's own "no value": JavaScript `undefined` (an optional
    /// slot, a missing element, `find`/`pop`/`Map.get`, `?.`) and Python's
    /// `None`, its only absent value.
    Undefined,
    /// JavaScript `null`. Only a source type that spells `null` (`T | null`)
    /// carries it; Python never produces it.
    Null,
    /// Python's `NotImplemented`, what a method answers for an operand it does
    /// not take. Only the type of such an answer carries it, around whatever else
    /// the method answers (`Optional(Optional(Money, Undefined), Declined)`).
    /// Where it leaves that type it is what `null` is.
    ///
    /// An argument that a call of a Python function leaves out is it too, where the
    /// parameter takes `None` and has another default (`size: int | None = 2`).
    Declined,
}

impl Absence {
    /// What JavaScript's `typeof` answers for it.
    #[must_use]
    pub const fn typeof_name(self) -> &'static str {
        match self {
            Self::Undefined => "undefined",
            Self::Null | Self::Declined => "object",
        }
    }
}

/// The messages of the `TypeError` an absent value throws where JavaScript
/// needs an object.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AbsentMessage {
    /// The message for the value's one absent case, or for `undefined` when it
    /// can be `null` too.
    pub message: String,
    /// The message for `null`, when the value can also be `undefined`.
    pub null: Option<String>,
    /// The key `key in value` looks for, when that is the use: a primitive in an
    /// erased value throws too.
    pub searched: Option<String>,
}

impl AbsentMessage {
    /// The message when the value is `absence`.
    #[must_use]
    pub fn of(&self, absence: Absence) -> &str {
        match (absence, &self.null) {
            (Absence::Null, Some(null)) => null,
            _ => &self.message,
        }
    }
}

impl From<String> for AbsentMessage {
    fn from(message: String) -> Self {
        Self {
            message,
            null: None,
            searched: None,
        }
    }
}

impl std::fmt::Display for AbsentMessage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "\"{}\"", self.message)?;
        if let Some(null) = &self.null {
            write!(formatter, " or \"{null}\"")?;
        }
        Ok(())
    }
}

impl Absence {
    /// The JavaScript spelling of this absent value.
    #[must_use]
    pub const fn js_text(self) -> &'static str {
        match self {
            Self::Undefined => "undefined",
            Self::Null | Self::Declined => "null",
        }
    }

    /// The runtime kind of this absent value.
    #[must_use]
    pub const fn unknown_kind(self) -> UnknownKind {
        match self {
            Self::Undefined => UnknownKind::Undefined,
            Self::Null | Self::Declined => UnknownKind::Null,
        }
    }
}

/// The Rust width of a [`Type::FixedInt`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IntWidth {
    /// Rust `i32`: Bun's `int32`, a whole number from -2^31 to 2^31 - 1.
    I32,
    /// Rust `i64`: a counter proven integral and bounded that can be negative.
    I64,
    /// Rust `usize`: a counter or index proven never negative.
    Usize,
}

impl IntWidth {
    /// The Rust primitive type name for this width.
    #[must_use]
    pub const fn rust_name(self) -> &'static str {
        match self {
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::Usize => "usize",
        }
    }
}

/// A function type signature.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FunctionType {
    /// The type parameters the signature declares for itself (`<V>(value: V) => V`): the
    /// parts mention them, and each call says anew what they are. In an interned type they
    /// are the symbols [`crate::own_params`] gives.
    #[serde(default)]
    pub type_params: Vec<Symbol>,
    /// Parameter types in order.
    pub params: Vec<TypeId>,
    /// Index of the TypeScript rest parameter, when this signature has one.
    ///
    /// The rest parameter's type still appears in `params`; this flag records
    /// source call semantics so array parameters are not confused with `...args`.
    pub rest: Option<usize>,
    /// Number of leading parameters a call may not omit (those up to
    /// the last one before a rest that is neither optional nor defaulted). Not `Function.length`, which an
    /// optional `b?` does not stop: see the value's own `length`.
    ///
    /// This differs from `params.len()` when later parameters have defaults or
    /// when a rest parameter is present. `None` means the frontend does not know
    /// the source-level arity and consumers should fall back to `params.len()`.
    pub required_params: Option<usize>,
    /// Parameter indexes that use Rust mutable-reference ABI.
    ///
    /// This is a backend ABI detail for source object identity. It is empty for
    /// ordinary function values, and populated when codegen adapts a concrete
    /// mutating method into a structural function field.
    #[serde(default)]
    pub mutable_params: Vec<usize>,
    /// Return type.
    pub return_ty: TypeId,
    /// Whether the function is async.
    pub is_async: bool,
    /// Whether calls can leave through a source-language throw.
    pub may_throw: bool,
}

impl FunctionType {
    /// The type of a function that takes `params`, none of them a rest, and
    /// answers `return_ty`. Every other property has its ordinary value: write
    /// one that differs over it (`FunctionType { rest, ..FunctionType::new(..) }`),
    /// so that a new property is added here alone.
    #[must_use]
    pub const fn new(params: Vec<TypeId>, return_ty: TypeId) -> Self {
        Self {
            type_params: Vec::new(),
            params,
            rest: None,
            required_params: None,
            mutable_params: Vec::new(),
            return_ty,
            is_async: false,
            may_throw: false,
        }
    }
}

/// The parameters of a signature, one of which may collect the arguments from
/// its position on.
#[derive(Debug, Clone, Copy)]
pub struct ParameterList<'a> {
    /// Parameter types in order.
    pub types: &'a [TypeId],
    /// Index of the rest parameter.
    pub rest: Option<usize>,
}

impl ParameterList<'_> {
    /// The type the argument at `index` is passed at: its parameter's, or what
    /// the rest parameter is a list of. None for an argument the signature does
    /// not take, and for a rest whose type does not say what it collects
    /// (`...args: A`).
    #[must_use]
    pub fn argument(&self, index: usize, types: &TypeInterner) -> Option<TypeId> {
        let Some(rest) = self.rest.filter(|rest| *rest <= index) else {
            return self.types.get(index).copied();
        };
        let collected = *self.types.get(rest)?;
        let kind = types.get(collected)?;
        if let Type::List(item) = kind {
            Some(*item)
        } else if let Type::Tuple(items) = kind {
            items.get(index - rest).copied()
        } else {
            matches!(kind, Type::Unknown).then_some(collected)
        }
    }

    /// Whether some argument is passed at no type: an `any` or `unknown`
    /// parameter, or a rest that collects such values.
    #[must_use]
    pub fn takes_untyped(&self, types: &TypeInterner) -> bool {
        (0..self.types.len())
            .filter_map(|index| self.argument(index, types))
            .any(|param| matches!(types.get(param), Some(Type::Unknown)))
    }
}

impl FunctionType {
    /// The parameters.
    #[must_use]
    pub fn parameters(&self) -> ParameterList<'_> {
        ParameterList {
            types: &self.params,
            rest: self.rest,
        }
    }

    /// Whether a call may omit the argument of parameter `index`, one that is
    /// optional or has a default. A rest parameter collects arguments instead.
    #[must_use]
    pub fn may_omit(&self, index: usize) -> bool {
        self.rest != Some(index)
            && self
                .required_params
                .is_some_and(|required| index >= required)
    }
}

/// The tuples stored as one list type, each as the types of its positions.
type TupleLists = Vec<Vec<TypeId>>;

/// Interns and deduplicates types.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct TypeInterner {
    /// Interned types in insertion order.
    types: Vec<Type>,
    /// `types` inverted, so interning is a hash lookup rather than a scan.
    ///
    /// A derived cache, never serialized: a deserialized interner starts with
    /// it empty and [`Self::intern`] rebuilds it on first use. The linear scan
    /// it replaces made every `intern` O(types), which is quadratic over a
    /// program -- measured by `tests/compile_scaling.rs` in
    /// `smelt-codegen-rust` on deeply nested generic types. `intern`
    /// never stores a duplicate, so the index answers the id the scan found, the
    /// first equal type.
    #[serde(skip)]
    index: std::collections::HashMap<Type, TypeId>,
    /// How many entries of `types` the index covers: all of them, or it is
    /// rebuilt. A retired entry ([`Self::retire`]) repeats another, so the
    /// index can be shorter than the table.
    #[serde(skip)]
    indexed: usize,
    /// Types first asked for after lowering, by a consumer holding `&self`.
    ///
    /// Append-only, with ids that continue past `types`, so no existing id
    /// changes meaning. [`Self::all`] and [`Self::lookup`] deliberately do not
    /// see them: what the PROGRAM spells is a fixed set, and the backend's
    /// decisions about it must not depend on the order it renders in.
    #[serde(skip)]
    late: LateTypes,
    /// Types only a type argument names ([`Self::mentioning`]), with ids from
    /// [`MENTIONED`] up.
    ///
    /// The checker says what `T` is at a call whether or not the program holds
    /// a value of that type, and a type no value has is not one the program
    /// spells: [`Self::all`] and [`Self::lookup`] do not see it, and it takes no
    /// id of `types`, so stating an argument changes no decision and no name.
    #[serde(default)]
    mentioned: Vec<Type>,
    /// `mentioned` by type, as `index` is for `types`.
    #[serde(skip)]
    mentioned_index: std::collections::HashMap<Type, TypeId>,
    /// Whether a type not in the table yet is mentioned rather than spelled.
    #[serde(skip)]
    mentioning: bool,
    /// The tuples stored as a list, by the type of that list
    /// ([`Self::note_tuple_list`]).
    #[serde(default)]
    tuple_lists: std::collections::BTreeMap<u32, TupleLists>,
    /// The type arguments no value of a record or class is told apart by
    /// ([`Self::erase_params`]).
    #[serde(default)]
    erased_params: Vec<ErasedParams>,
    /// The unions that are part of themselves ([`Self::reserve_union`]), each with the
    /// name of the declaration it comes from.
    #[serde(default)]
    recursive: Vec<(TypeId, Symbol)>,
    /// The declarations that name themselves, by the type each is
    /// ([`Self::close_recursion`]).
    #[serde(default)]
    pub(crate) recursive_aliases: Vec<(TypeId, Symbol)>,
}

/// A record or class, the positions of its type arguments that are erased, and what they are.
type ErasedParams = (Symbol, Vec<usize>, Type);

/// The first id of a mentioned type; ids of `types` and `late` stay below it.
const MENTIONED: u32 = 1 << 31;

/// The append-only tail of a [`TypeInterner`].
#[derive(Default, Clone)]
struct LateTypes(FrozenVec<Box<Type>>);

impl std::fmt::Debug for LateTypes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LateTypes({})", self.0.len())
    }
}

/// `ty` in its interned form: union members in canonical order, deduplicated.
fn canonical(mut ty: Type) -> Type {
    if let Type::Union(items) = &mut ty {
        items.sort_unstable_by_key(|item| item.0);
        items.dedup();
    }
    ty
}

/// `ty` with `erased` for its type arguments at `positions`.
fn with_erased(mut ty: Type, positions: &[usize], erased: TypeId) -> Type {
    if let Type::Class { args, .. } = &mut ty {
        for position in positions {
            if let Some(arg) = args.get_mut(*position) {
                *arg = erased;
            }
        }
    }
    ty
}

/// The one type a union has, when it has no other: `T | number` at `number` is
/// `number`.
fn only_member(ty: &Type) -> Option<TypeId> {
    let Type::Union(items) = ty else { return None };
    let (first, others) = items.split_first()?;
    others.iter().all(|item| item == first).then_some(*first)
}

impl TypeInterner {
    /// Returns the `TypeId` for `ty`, inserting it if needed.
    ///
    /// A late id is `types.len() + i`, so a type interned after a late one
    /// would take a late type's id. Rather than assume interning has finished
    /// before any [`Self::intern_late`] (a `debug_assert!` used to, which a
    /// release build skipped), the late tail is first appended to `types` in
    /// order: every late id then names the same type at the same position, and
    /// the new type gets the next free id.
    pub fn intern(&mut self, mut ty: Type) -> TypeId {
        self.absorb_late();
        if let Some((_, positions, erased)) = self.erased_params_of(&ty).cloned() {
            let erased = self.intern(erased);
            ty = with_erased(ty, &positions, erased);
        }
        if let Type::Function(function) = &ty
            && let Some(Closed::As(function)) = closed(self, function)
        {
            ty = Type::Function(function);
        }
        if let Some(base) = self.resolved_mapped(&ty).or_else(|| only_member(&ty)) {
            return base;
        }
        // Union identity must not depend on source spelling order. Besides
        // deduplicating equivalent types, canonical member order gives Rust
        // codegen one stable tagged-enum definition for `A | B` and `B | A`.
        ty = canonical(ty);
        if let Some(known) = self.absent_or_itself(&ty) {
            return known;
        }
        if self.indexed != self.types.len() {
            // First occurrence wins, as the scan did, should a deserialized
            // table ever carry a duplicate.
            let mut index = std::collections::HashMap::with_capacity(self.types.len());
            for (idx, existing) in self.types.iter().enumerate() {
                index
                    .entry(existing.clone())
                    .or_insert_with(|| TypeId(id_index(idx)));
            }
            self.index = index;
            self.indexed = self.types.len();
        }
        if let Some(id) = self.index.get(&ty) {
            return *id;
        }
        // A type built from a mentioned one is mentioned too: a spelled type
        // has only spelled parts.
        if self.mentioning || ty.children().any(Self::is_mentioned) {
            return self.mention(ty);
        }
        let id = TypeId(id_index(self.types.len()));
        self.index.insert(ty.clone(), id);
        self.types.push(ty);
        self.indexed = self.types.len();
        id
    }

    /// The id of a union its own arms are made with: `Json` in
    /// `type Json = number | Json[]`, whose name is `declared`. [`Self::define_union`]
    /// says what it is.
    pub fn reserve_union(&mut self, declared: Symbol) -> TypeId {
        self.absorb_late();
        let id = TypeId(id_index(self.types.len()));
        // No other type is a union of this one alone, so nothing meets it in the index.
        self.types.push(Type::Union(vec![id]));
        self.recursive.push((id, declared));
        id
    }

    /// `arms` are those of the union `id` ([`Self::reserve_union`]).
    ///
    /// From here on a union written with the same arms is this one, however far
    /// it is written out: `number | Json[]` names the list that holds `id`.
    pub fn define_union(&mut self, id: TypeId, arms: Vec<TypeId>) {
        let union = canonical(Type::Union(arms));
        if let Some(reserved) = self.types.get_mut(id.0 as usize) {
            *reserved = union;
        }
        // The next `intern` builds the index again.
        self.index.clear();
        self.indexed = 0;
    }

    /// `ty`, where it is the absent values and the arms of a union that is part of itself
    /// (`null | number | Json[]`): that union with its absences outside, as
    /// [`Self::close_recursion`] made it. With them inside, its parts would hold another
    /// type than the union does, and each time it is written out would make one more.
    fn absent_or_itself(&mut self, ty: &Type) -> Option<TypeId> {
        let Type::Union(arms) = ty else { return None };
        if self.recursive.is_empty() {
            return None;
        }
        let is = |arm: TypeId, absent: &Type| self.get(arm) == Some(absent);
        let (absent, own): (Vec<_>, Vec<_>) = arms
            .iter()
            .partition(|arm| is(**arm, &Type::UNDEFINED) || is(**arm, &Type::NULL));
        if absent.is_empty() {
            return None;
        }
        let has = |wanted: &Type| absent.iter().any(|arm| is(*arm, wanted));
        let (undefined, null) = (has(&Type::UNDEFINED), has(&Type::NULL));
        let (union, _) = *self.recursive.iter().find(
            |(union, _)| matches!(self.get(*union), Some(Type::Union(known)) if *known == own),
        )?;
        Some(crate::type_normalize::rebuild_optional(
            self, union, undefined, null,
        ))
    }

    /// Whether `ty` is a union that is part of itself.
    #[must_use]
    pub fn is_part_of_itself(&self, ty: TypeId) -> bool {
        self.recursion_name(ty).is_some()
    }

    /// The name of the declaration that the union `ty` comes from, when it is part of itself.
    #[must_use]
    pub fn recursion_name(&self, ty: TypeId) -> Option<Symbol> {
        // They are in the order their ids were given.
        let at = self
            .recursive
            .binary_search_by_key(&ty.0, |(union, _)| union.0);
        at.ok()
            .and_then(|at| self.recursive.get(at))
            .map(|(_, name)| *name)
    }

    /// The unions that are part of themselves, each with the name of the declaration it
    /// comes from.
    #[must_use]
    pub fn recursive_unions(&self) -> &[(TypeId, Symbol)] {
        &self.recursive
    }

    /// The declaration that names itself and is `ty`.
    #[must_use]
    pub fn recursive_alias(&self, ty: TypeId) -> Option<Symbol> {
        let found = self.recursive_aliases.iter().find(|(own, _)| *own == ty);
        found.map(|(_, name)| *name)
    }

    /// From now on every type `name` has `erased` for its type arguments at `positions`,
    /// whatever it is written with. A record that holds itself at a larger argument each time
    /// (`interface Nest<T> { next?: Nest<T[]> }`) has no end of types otherwise.
    pub fn erase_params(&mut self, name: Symbol, positions: &[usize], erased: Type) {
        if self.erased_params.iter().all(|(known, ..)| *known != name) {
            self.erased_params.push((name, positions.to_vec(), erased));
        }
    }

    /// The positions of the type parameters of the record or class `name` that are erased.
    #[must_use]
    pub fn erased_positions(&self, name: Symbol) -> &[usize] {
        let mut all = self.erased_params.iter();
        all.find(|(known, ..)| *known == name)
            .map_or(&[], |(_, positions, _)| positions)
    }

    /// What is erased of the arguments of `ty`, where one is not yet.
    fn erased_params_of(&self, ty: &Type) -> Option<&ErasedParams> {
        let Type::Class { name, args } = ty else {
            return None;
        };
        let found = self
            .erased_params
            .iter()
            .find(|(known, ..)| known == name)?;
        let (_, positions, erased) = found;
        let is_kept = |position: &usize| {
            args.get(*position)
                .is_some_and(|arg| self.get(*arg) != Some(erased))
        };
        positions.iter().any(is_kept).then_some(found)
    }

    /// Notes that `list` stores a tuple whose positions have the types
    /// `positions`.
    ///
    /// The list types all its elements as one union, so what a position holds is
    /// said here alone. Several tuples can be stored as one list type, and so can
    /// a plain array of it: a position's type is a hint, never a promise.
    pub fn note_tuple_list(&mut self, list: TypeId, positions: Vec<TypeId>) {
        let known = self.tuple_lists.entry(list.0).or_default();
        if !known.contains(&positions) {
            known.push(positions);
        }
    }

    /// The types the tuples stored as `list` have at each position, the first
    /// position first.
    #[must_use]
    pub fn tuple_list_positions(&self, list: TypeId) -> Vec<Vec<TypeId>> {
        let tuples = self.tuple_lists.get(&list.0).map_or(&[][..], Vec::as_slice);
        let length = tuples.iter().map(Vec::len).max().unwrap_or(0);
        (0..length)
            .map(|position| {
                let mut types = Vec::new();
                for ty in tuples.iter().filter_map(|tuple| tuple.get(position)) {
                    if !types.contains(ty) {
                        types.push(*ty);
                    }
                }
                types
            })
            .collect()
    }

    /// The id of `ty` among the mentioned types, adding it if needed.
    fn mention(&mut self, ty: Type) -> TypeId {
        let id_at = |index| TypeId(MENTIONED | id_index(index));
        if self.mentioned_index.len() != self.mentioned.len() {
            // Never holds a duplicate: this function is its only writer.
            let known = self.mentioned.iter().cloned().enumerate();
            self.mentioned_index = known.map(|(index, ty)| (ty, id_at(index))).collect();
        }
        if let Some(id) = self.mentioned_index.get(&ty) {
            return *id;
        }
        let id = id_at(self.mentioned.len());
        self.mentioned_index.insert(ty.clone(), id);
        self.mentioned.push(ty);
        id
    }

    /// Whether types interned from here on are mentioned by a type argument
    /// instead of spelled by the program. Returns the previous answer, for the
    /// caller to put back.
    pub const fn set_mentioning(&mut self, mentioning: bool) -> bool {
        std::mem::replace(&mut self.mentioning, mentioning)
    }

    /// Whether types are being mentioned ([`Self::set_mentioning`]).
    #[must_use]
    pub const fn is_mentioning(&self) -> bool {
        self.mentioning
    }

    /// Whether `id` is a type only a type argument names.
    #[must_use]
    pub const fn is_mentioned(id: TypeId) -> bool {
        id.0 & MENTIONED != 0
    }

    /// `id`, or the spelled type equal to it when the program came to spell
    /// the type after an argument mentioned it.
    #[must_use]
    pub fn settled(&self, id: TypeId) -> TypeId {
        if !Self::is_mentioned(id) {
            return id;
        }
        self.get(id)
            .and_then(|ty| ty.try_map_children(|child| Some(self.settled(child))))
            .and_then(|ty| self.lookup(&ty))
            .unwrap_or(id)
    }

    /// Take out of the table each type `replaced` names, once a pass has put the
    /// type it maps to everywhere the program spelled it.
    ///
    /// [`Self::all`] is what the program spells, and a consumer emits an item for
    /// each class it finds there. No id changes meaning but those replaced, which
    /// nothing holds any more: each names [`Type::Never`], the type of no value.
    pub fn retire(&mut self, replaced: &std::collections::HashMap<TypeId, TypeId>) {
        self.absorb_late();
        let current = |id: TypeId| replaced.get(&id).copied().unwrap_or(id);
        for (index, ty) in self.types.iter_mut().enumerate() {
            let id = TypeId(id_index(index));
            if current(id) != id {
                *ty = Type::Never;
            }
        }
        // The first use rebuilds it from the table.
        self.index.clear();
        self.indexed = 0;
        for tuple in self.tuple_lists.values_mut().flatten() {
            for position in tuple {
                *position = current(*position);
            }
        }
        let lists = std::mem::take(&mut self.tuple_lists);
        for (list, tuples) in lists {
            for positions in tuples {
                self.note_tuple_list(current(TypeId(list)), positions);
            }
        }
    }

    /// The base a mapped type resolves to, when it is no longer deferred.
    ///
    /// TypeScript keeps a mapped type unevaluated only while its base is a
    /// type parameter: `Partial<T>` stays a mapped type, `Partial<number>` is
    /// `number`. Interning [`Type::Mapped`] of any other base is the base, so a
    /// substitution that fixes `T` in `Partial<T>`, wherever it rebuilds the
    /// type, stores the instance exactly as the mapped type was stored: as
    /// its base. A mapped type over a mapped type (`Partial<Pick<T, K>>`) is
    /// still one deferred mapped type over the same parameter: the inner one.
    fn resolved_mapped(&self, ty: &Type) -> Option<TypeId> {
        let Type::Mapped(base) = ty else {
            return None;
        };
        (!matches!(self.get(*base), Some(Type::TypeParam { .. }))).then_some(*base)
    }

    #[must_use]
    /// Whether `id` is an optional whose outer absent value is `null`
    /// (`Optional(T, Null)`), so its `None` erases as `null`.
    pub fn absent_is_null(&self, id: TypeId) -> bool {
        matches!(self.get(id), Some(Type::Optional(_, Absence::Null)))
    }

    #[must_use]
    /// The id `rewritten` is interned under. The absent value is part of the
    /// optional's structure (`Type::Optional(T, Absence)`), so a rewrite
    /// layer by layer keeps it and this is [`Self::lookup`]; `like` is kept
    /// for callers that rebuild a layer around another present type.
    pub fn lookup_like(&self, _like: TypeId, rewritten: &Type) -> Option<TypeId> {
        self.lookup(rewritten)
    }

    /// How many late types there are.
    #[must_use]
    pub fn late_count(&self) -> usize {
        self.late.0.len()
    }

    /// Drop the late types the program does not name (`is_named`): a consumer that asked
    /// about them holds none any more, and [`Self::all`] stays what the program spells
    /// when the next type is interned. A pass may have written the others into it.
    ///
    /// One that a named type follows keeps its place, as [`Type::Never`] (see
    /// [`Self::retire`]).
    pub fn forget_late(&mut self, is_named: impl Fn(TypeId) -> bool) {
        let first = self.types.len();
        let mut late = std::mem::take(&mut self.late).0.into_vec();
        let mut kept = 0;
        for (index, ty) in late.iter_mut().enumerate() {
            let place = index.saturating_add(1);
            if is_named(TypeId(id_index(first.saturating_add(index)))) {
                kept = place;
            } else {
                **ty = Type::Never;
            }
        }
        late.truncate(kept);
        for ty in late {
            self.late.0.push(ty);
        }
    }

    /// Take out of the table each type after the first `known` that the program does not
    /// name (`is_named`): a pass that adds types also asked about those. Like one that
    /// [`Self::retire`] takes out, each names [`Type::Never`] from then on.
    pub fn forget_added(&mut self, known: usize, is_named: impl Fn(TypeId) -> bool) {
        self.absorb_late();
        for (index, ty) in self.types.iter_mut().enumerate().skip(known) {
            if !is_named(TypeId(id_index(index))) {
                *ty = Type::Never;
            }
        }
        // The first use rebuilds it from the table.
        self.index.clear();
        self.indexed = 0;
    }

    /// Move the late types into the table, keeping their ids: [`Self::all`] has them too
    /// from here on.
    pub fn absorb_late(&mut self) {
        if self.late.0.is_empty() {
            return;
        }
        let late = std::mem::take(&mut self.late).0.into_vec();
        for ty in late {
            let id = TypeId(id_index(self.types.len()));
            if self.indexed == self.types.len() {
                self.index.entry((*ty).clone()).or_insert(id);
                self.indexed += 1;
            }
            self.types.push(*ty);
        }
    }

    /// `ty` with its mapped-type layer taken off ([`Type::Mapped`]): the type a
    /// value of it is stored and rendered as. The interner keeps at most one
    /// layer, directly over a type parameter.
    #[must_use]
    pub fn stored(&self, ty: TypeId) -> TypeId {
        match self.get(ty) {
            Some(&Type::Mapped(base)) => base,
            _ => ty,
        }
    }

    #[must_use]
    /// Returns the id `ty` is already interned under, without inserting it.
    ///
    /// For read-only consumers (codegen holds `&Mir`). Unions are canonicalized
    /// as [`Self::intern`] does. Falls back to a scan when the index was not
    /// rebuilt since deserialization.
    pub fn lookup(&self, ty: &Type) -> Option<TypeId> {
        if let Some((_, positions, erased)) = self.erased_params_of(ty) {
            let erased = self.lookup(erased)?;
            return self.lookup(&with_erased(ty.clone(), positions, erased));
        }
        if let Type::Function(function) = ty {
            match closed(&mut Known(self), function) {
                Some(Closed::As(function)) => return self.lookup(&Type::Function(function)),
                Some(Closed::Absent) => return None,
                None => {}
            }
        }
        if let Some(base) = self.resolved_mapped(ty).or_else(|| only_member(ty)) {
            return Some(base);
        }
        let canonical;
        let ty = if let Type::Union(items) = ty {
            let mut items = items.clone();
            items.sort_unstable_by_key(|item| item.0);
            items.dedup();
            canonical = Type::Union(items);
            &canonical
        } else {
            ty
        };
        if self.indexed == self.types.len() {
            return self.index.get(ty).copied();
        }
        self.types
            .iter()
            .position(|existing| existing == ty)
            .map(|idx| TypeId(id_index(idx)))
    }

    /// Returns the id of `ty` through a shared reference, adding it if the
    /// program does not spell it.
    ///
    /// This is what lets codegen, which holds `&Mir`, name a type it derives
    /// (the answer type of an operation, a substituted field) without lowering
    /// having to predict it.
    #[must_use]
    pub fn intern_late(&self, ty: Type) -> TypeId {
        if let Some(id) = self.lookup(&ty) {
            return id;
        }
        let ty = if let Type::Function(function) = &ty
            && let Some(Closed::As(function)) = closed(&mut Late(self), function)
        {
            Type::Function(function)
        } else {
            canonical(ty)
        };
        let late = &self.late.0;
        let existing = (0..late.len()).find(|&index| late.get(index) == Some(&ty));
        let index = existing.unwrap_or_else(|| {
            late.push(Box::new(ty));
            late.len() - 1
        });
        TypeId(id_index(self.types.len() + index))
    }

    #[must_use]
    /// Looks up a type by ID.
    pub fn get(&self, id: TypeId) -> Option<&Type> {
        if Self::is_mentioned(id) {
            return self.mentioned.get((id.0 & !MENTIONED) as usize);
        }
        let index = id.0 as usize;
        self.types
            .get(index)
            .or_else(|| self.late.0.get(index.checked_sub(self.types.len())?))
    }

    #[must_use]
    /// Returns all interned types in insertion order.
    pub fn all(&self) -> &[Type] {
        &self.types
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The child at a position is the one that steps of one reach, after any steps, and the
    /// ones after it follow.
    #[test]
    fn a_child_taken_by_its_position_is_the_one_steps_reach() {
        let [first, second, third] = [TypeId(0), TypeId(1), TypeId(2)];
        let function = FunctionType::new(vec![first, second], third);
        for kind in [
            Type::String,
            Type::List(first),
            Type::Dict(first, second),
            Type::Union(vec![first, second, third]),
            Type::Function(function),
        ] {
            let all: Vec<TypeId> = kind.children().collect();
            for taken in 0..=all.len() {
                for position in 0..=all.len() {
                    let mut children = kind.children();
                    children.by_ref().take(taken).for_each(drop);
                    let at = taken + position;
                    assert_eq!(children.nth(position), all.get(at).copied());
                    let rest = all.get(at + 1..).unwrap_or_default();
                    assert_eq!(children.collect::<Vec<_>>(), rest);
                }
            }
        }
    }

    #[test]
    fn a_retired_type_is_found_no_more_and_moves_no_other() {
        let mut types = TypeInterner::default();
        let string = types.intern(Type::String);
        let strings = types.intern(Type::List(string));
        let float = types.intern(Type::Float);
        let floats = types.intern(Type::List(float));
        types.note_tuple_list(strings, vec![string, strings]);
        types.retire(&[(string, string), (strings, floats)].into());
        assert_eq!(types.lookup(&Type::List(string)), None);
        assert_eq!(types.get(strings), Some(&Type::Never));
        assert_eq!(types.lookup(&Type::List(float)), Some(floats));
        assert_eq!(
            types.tuple_list_positions(floats),
            [vec![string], vec![floats]]
        );
        // Spelled again, it is a type of its own.
        let again = types.intern(Type::List(string));
        assert!(![string, strings, float, floats].contains(&again));
        assert_eq!(types.intern(Type::List(string)), again);
    }

    #[test]
    fn a_mentioned_type_leaves_what_the_program_spells_unchanged() {
        let mut types = TypeInterner::default();
        let string = types.intern(Type::String);
        types.set_mentioning(true);
        assert_eq!(types.intern(Type::String), string);
        let float = types.intern(Type::Float);
        types.set_mentioning(false);
        // Built from a mentioned type, so mentioned.
        let floats = types.intern(Type::List(float));
        assert!(TypeInterner::is_mentioned(float) && TypeInterner::is_mentioned(floats));
        assert_eq!(types.get(floats), Some(&Type::List(float)));
        assert_eq!(types.all(), [Type::String].as_slice());
        assert_eq!(types.lookup(&Type::Float), None);
        assert_eq!(types.settled(floats), floats);

        // Once the program spells the type, the argument names that one.
        let spelled = types.intern(Type::Float);
        assert_eq!(spelled, TypeId(1));
        let list = types.intern(Type::List(spelled));
        assert_eq!(types.settled(floats), list);
    }

    #[test]
    fn a_late_type_extends_the_table_without_changing_what_it_spells() {
        let mut types = TypeInterner::default();
        let string = types.intern(Type::String);
        let late = types.intern_late(Type::Float);
        assert_eq!(types.intern_late(Type::String), string);
        assert_eq!(types.intern_late(Type::Float), late);
        assert_eq!(types.get(late), Some(&Type::Float));
        assert_eq!(types.all(), [Type::String].as_slice());
        assert_eq!(types.lookup(&Type::Float), None);
    }

    #[test]
    fn a_forgotten_late_type_is_never_spelled() {
        let mut types = TypeInterner::default();
        types.intern(Type::String);
        let late = types.intern_late(Type::Float);
        types.forget_late(|_| false);
        assert_eq!(types.get(late), None);
        types.intern(Type::Bool);
        assert_eq!(types.all(), [Type::String, Type::Bool]);
    }

    /// The program may name some of the late types; one before it keeps its place.
    #[test]
    fn a_named_late_type_is_not_forgotten() {
        let mut types = TypeInterner::default();
        types.intern(Type::String);
        let asked = types.intern_late(Type::BigInt);
        let named = types.intern_late(Type::Float);
        let last = types.intern_late(Type::Int);
        types.forget_late(|ty| ty == named);
        assert_eq!(types.get(asked), Some(&Type::Never));
        assert_eq!(types.get(named), Some(&Type::Float));
        assert_eq!(types.get(last), None);
        types.intern(Type::Bool);
        assert_eq!(
            types.all(),
            [Type::String, Type::Never, Type::Float, Type::Bool]
        );
    }

    #[test]
    fn a_type_a_pass_only_asked_about_is_taken_out() {
        let mut types = TypeInterner::default();
        types.intern(Type::String);
        let known = types.all().len();
        let asked = types.intern(Type::Float);
        let named = types.intern(Type::Bool);
        types.forget_added(known, |ty| ty == named);
        assert_eq!(types.get(asked), Some(&Type::Never));
        assert_eq!(types.lookup(&Type::Float), None);
        assert_eq!(types.lookup(&Type::Bool), Some(named));
        assert_eq!(types.all(), [Type::String, Type::Never, Type::Bool]);
    }

    /// Interning after a late type keeps the late id's meaning and gives the
    /// new type a fresh id (the hazard the old `debug_assert!` only guarded in
    /// debug builds).
    #[test]
    fn interning_after_a_late_type_keeps_every_id() {
        let mut types = TypeInterner::default();
        let string = types.intern(Type::String);
        let late = types.intern_late(Type::Float);
        let bool_id = types.intern(Type::Bool);
        assert_ne!(bool_id, late);
        assert_eq!(types.get(late), Some(&Type::Float));
        assert_eq!(types.get(string), Some(&Type::String));
        assert_eq!(types.get(bool_id), Some(&Type::Bool));
        assert_eq!(types.intern(Type::Float), late);
        assert_eq!(types.intern_late(Type::Float), late);
    }

    /// Two tuples can be stored as one list type: a position then has the types
    /// of both, and one past the shorter tuple those of the longer.
    #[test]
    fn a_tuple_list_says_what_each_position_holds() {
        let mut types = TypeInterner::default();
        let string = types.intern(Type::String);
        let float = types.intern(Type::Float);
        let element = types.intern(Type::Union(vec![string, float]));
        let list = types.intern(Type::List(element));
        assert_eq!(types.tuple_list_positions(list), Vec::<Vec<TypeId>>::new());

        types.note_tuple_list(list, vec![string, float]);
        types.note_tuple_list(list, vec![string, float]);
        assert_eq!(types.tuple_list_positions(list), [[string], [float]]);
        types.note_tuple_list(list, vec![float, float, string]);
        assert_eq!(
            types.tuple_list_positions(list),
            [vec![string, float], vec![float], vec![string]]
        );
    }

    #[test]
    fn canonicalizes_union_member_order() {
        let mut types = TypeInterner::default();
        let string = types.intern(Type::String);
        let float = types.intern(Type::Float);

        let first = types.intern(Type::Union(vec![string, float, string]));
        let second = types.intern(Type::Union(vec![float, string]));

        assert_eq!(first, second);
        assert_eq!(types.get(first), Some(&Type::Union(vec![string, float])));
    }

    /// The shared runtime-kind map: every object-shaped concrete type is an
    /// `"object"` (a `Map` and a generator included, which drifted copies left
    /// out), a list is an array, and the types that do not fix a kind answer
    /// `None` so each caller decides them.
    #[test]
    fn runtime_kind_classifies_concrete_types() {
        let mut types = TypeInterner::default();
        let string = types.intern(Type::String);
        let float = types.intern(Type::Float);

        let object = Some(UnknownKind::Object);
        assert_eq!(Type::JsMap(string, float).runtime_kind(), object);
        assert_eq!(Type::Dict(string, float).runtime_kind(), object);
        assert_eq!(Type::Set(float).runtime_kind(), object);
        assert_eq!(
            Type::Generator {
                is_async: false,
                yield_ty: float,
                return_ty: float,
                next_ty: float,
            }
            .runtime_kind(),
            object
        );
        assert_eq!(Type::List(float).runtime_kind(), Some(UnknownKind::Array));
        assert_eq!(
            Type::Future(float).runtime_kind(),
            Some(UnknownKind::Promise)
        );
        assert_eq!(Type::Int.runtime_kind(), Some(UnknownKind::Number));
        assert_eq!(Type::BigInt.runtime_kind(), Some(UnknownKind::BigInt));
        assert_eq!(Type::Union(vec![string, float]).runtime_kind(), None);
        assert_eq!(
            Type::Optional(float, Absence::Undefined).runtime_kind(),
            None
        );
        assert_eq!(Type::UNDEFINED.runtime_kind(), None);
        assert_eq!(Type::Unknown.runtime_kind(), None);
    }

    /// A mapped type is one child deep, its base: walks and rewrites reach the
    /// type parameter inside it. Its run-time kind is its base's, which a
    /// type parameter does not fix (`Partial<number>` is a number).
    #[test]
    fn mapped_type_is_its_base_one_level_down() {
        let mut types = TypeInterner::default();
        let param = types.intern(Type::TypeParam { name: Symbol(0) });
        let float = types.intern(Type::Float);
        let mapped = Type::Mapped(param);
        assert_eq!(mapped.children().collect::<Vec<_>>(), vec![param]);
        assert_eq!(
            mapped.try_map_children(|child| (child == param).then_some(float)),
            Some(Type::Mapped(float))
        );
        assert_eq!(mapped.runtime_kind(), None);
    }

    /// TypeScript defers a mapped type only over a type parameter: interning
    /// one over any other type (`Partial<number>`, what substituting `T` in
    /// `Partial<T>` builds) is that type, and one over a mapped type
    /// (`Partial<Pick<T, K>>`) is the inner one. Only the layer over the
    /// parameter is stored, and `stored` takes it off.
    #[test]
    fn mapped_type_is_deferred_only_over_a_type_parameter() {
        let mut types = TypeInterner::default();
        let param = types.intern(Type::TypeParam { name: Symbol(0) });
        let float = types.intern(Type::Float);
        let mapped = types.intern(Type::Mapped(param));
        assert_ne!(mapped, param);
        assert_eq!(types.intern(Type::Mapped(float)), float);
        assert_eq!(types.intern(Type::Mapped(mapped)), mapped);
        assert_eq!(types.lookup(&Type::Mapped(float)), Some(float));
        assert_eq!(types.stored(mapped), param);
        assert_eq!(types.stored(float), float);
    }

    /// `typeof x === "object"` holds for arrays, promises and `null` as well as
    /// objects; every other test is exact.
    #[test]
    fn unknown_kind_satisfies_follows_typeof() {
        for kind in [
            UnknownKind::Object,
            UnknownKind::Array,
            UnknownKind::Promise,
            UnknownKind::Null,
        ] {
            assert!(kind.satisfies(UnknownKind::Object), "{kind:?}");
            assert_eq!(kind.typeof_name(), "object");
        }
        assert!(UnknownKind::Array.satisfies(UnknownKind::Array));
        assert!(!UnknownKind::Object.satisfies(UnknownKind::Array));
        assert!(!UnknownKind::Function.satisfies(UnknownKind::Object));
        assert!(!UnknownKind::Undefined.satisfies(UnknownKind::Object));
        assert_eq!(UnknownKind::Function.typeof_name(), "function");
        assert_eq!(UnknownKind::Undefined.typeof_name(), "undefined");
    }
}

#[cfg(test)]
mod type_children_tests {
    use super::*;

    fn id(index: u32) -> TypeId {
        TypeId(index)
    }

    #[test]
    fn children_lists_a_function_then_its_return() {
        let function = Type::Function(FunctionType::new(vec![id(1), id(2)], id(3)));
        assert_eq!(
            function.children().collect::<Vec<_>>(),
            [id(1), id(2), id(3)]
        );
    }

    #[test]
    fn children_covers_every_slot_of_a_generator() {
        let generator = Type::Generator {
            is_async: true,
            yield_ty: id(1),
            return_ty: id(2),
            next_ty: id(3),
        };
        assert_eq!(
            generator.children().collect::<Vec<_>>(),
            [id(1), id(2), id(3)]
        );
        assert_eq!(Type::Bool.children().count(), 0);
    }

    #[test]
    fn map_children_rewrites_in_children_order_and_keeps_the_rest() {
        let generator = Type::Generator {
            is_async: true,
            yield_ty: id(1),
            return_ty: id(2),
            next_ty: id(3),
        };
        let mapped = generator.try_map_children(|child| Some(TypeId(child.0 + 10)));
        assert_eq!(
            mapped,
            Some(Type::Generator {
                is_async: true,
                yield_ty: id(11),
                return_ty: id(12),
                next_ty: id(13),
            })
        );
    }

    /// An unevaluated indexed access is made of its object then its index:
    /// the walks that substitute a call's bindings reach both, and it fixes
    /// no runtime kind (it is not a value's type).
    #[test]
    fn indexed_access_holds_its_object_then_its_index() {
        let access = Type::IndexedAccess {
            object: id(1),
            index: id(2),
        };
        assert_eq!(access.children().collect::<Vec<_>>(), [id(1), id(2)]);
        assert_eq!(
            access.try_map_children(|child| Some(TypeId(child.0 + 10))),
            Some(Type::IndexedAccess {
                object: id(11),
                index: id(12),
            })
        );
        assert_eq!(access.runtime_kind(), None);
    }

    #[test]
    fn map_children_stops_when_a_child_is_declined() {
        let tuple = Type::Tuple(vec![id(1), id(2)]);
        assert_eq!(
            tuple.try_map_children(|child| (child != id(2)).then_some(child)),
            None
        );
    }
}
