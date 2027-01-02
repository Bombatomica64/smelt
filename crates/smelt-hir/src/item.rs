//! Items (functions, classes, interfaces, type aliases, and constants).

use serde::{Deserialize, Serialize};

use crate::{
    expr::{Literal, Param},
    ids::{BodyId, ExprId, ItemId, Span, Symbol, TypeId},
    ty::FunctionType,
};

/// A top-level item in the HIR.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Item {
    /// A function item.
    Function(Function),
    /// A class item.
    Class(Box<Class>),
    /// An interface item.
    Interface(Interface),
    /// A type alias item.
    TypeAlias(TypeAlias),
    /// A constant item.
    Const(ConstItem),
    /// A module-level mutable binding lifted to a global.
    MutableGlobal(MutableGlobalItem),
}

/// Visibility modifier for items.
///
/// The three source-level modifiers (`Public`, `Private`, `Protected`) are
/// *compile-time* restrictions: a TypeScript `private x` (like a Python `_x`)
/// is an ordinary own property of the instance at runtime, only the type
/// checker refuses to name it from outside the class. `Hidden` is the separate,
/// stronger notion: a slot that is not an own property at all, so it must stay
/// invisible to the erased object view, key enumeration, JSON and structural
/// equality. Use [`Visibility::is_own_property`] rather than matching `Private`
/// when the question is "does this field exist at runtime?".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Visibility {
    /// Public visibility.
    Public,
    /// Private visibility: a compile-time restriction over a real own property.
    Private,
    /// Protected visibility: a compile-time restriction over a real own property.
    Protected,
    /// Not an own property at runtime. Covers a JavaScript `#name` private
    /// field (which is a private *name*, not a string-keyed property) and
    /// compiler-synthesized storage slots such as
    /// [`crate::CLASS_INDEX_STORE_FIELD`].
    Hidden,
}

impl Visibility {
    /// Whether a field with this visibility is an own property of the instance
    /// at runtime, and therefore participates in the erased object view,
    /// `Object.keys`, `JSON.stringify` and structural equality.
    ///
    /// Every source-level modifier answers `true`; only [`Visibility::Hidden`]
    /// answers `false`.
    #[must_use]
    pub const fn is_own_property(self) -> bool {
        !matches!(self, Self::Hidden)
    }
}

/// Distinguishes how a class gets its shape.
///
/// Used by the Python frontend (and by codegen) to pick the right derived
/// traits and constructor strategy.  TypeScript classes are `ClassKind::Plain`
/// unless declared `abstract`, in which case they are `ClassKind::Abstract`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClassKind {
    /// A plain class with an explicit constructor (`__init__` / `constructor`).
    Plain,
    /// An abstract class. It may contribute fields and method signatures, but
    /// cannot be constructed directly.
    Abstract,
    /// A `@dataclass`-annotated class (or any class whose metaclass implements
    /// PEP 681 `dataclass_transform`).  The frontend synthesizes an explicit
    /// `__init__` into HIR so MIR sees no difference from a plain class.
    /// `frozen` mirrors the `frozen=True` parameter.
    DataclassLike {
        /// Whether the dataclass is frozen.
        frozen: bool,
        /// The fields its generated `__eq__` compares, in order: those with no
        /// `compare=False`. `None` when it generates none (`eq=False`).
        compared: Option<Vec<Symbol>>,
    },
}

/// A function item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Function {
    /// The name of the function.
    pub name: Symbol,
    /// Source location of the function declaration.
    pub span: Span,
    /// Generic type parameters declared by the function.
    ///
    /// A generic free function such as `function identity<T>(x: T): T` carries
    /// its declared type parameters here so MIR and codegen can emit real Rust
    /// generics (`fn identity<T>(x: T) -> T`) instead of erasing `T` to
    /// `SmeltUnknown`. Non-generic functions and class members (whose generics
    /// come from the owning class) leave this empty.
    pub type_params: Vec<TypeParamDef>,
    /// Parameters of the function.
    pub params: Vec<Param>,
    /// Index of the rest parameter, if this function declares one.
    pub rest: Option<usize>,
    /// Number of leading parameters a call may not omit: those before the
    /// first optional (`b?`), defaulted or rest parameter.
    pub required_params: Option<usize>,
    /// JavaScript `Function.prototype.length` of this function's value
    /// (ECMA-262 `FunctionLength`): the formal parameters before the first one
    /// with an initializer or the rest parameter. An optional parameter without
    /// a default (`b?`) does NOT stop the count, so it can exceed
    /// [`Self::required_params`]. `None` falls back to `required_params`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<usize>,
    /// Return type of the function.
    pub return_ty: TypeId,
    /// Whether this function is async.
    pub is_async: bool,
    /// Whether this function should be emitted as a native Rust test.
    pub is_test: bool,
    /// Optional body of the function.
    pub body: Option<BodyId>,
    /// The owner of this function (module or class).
    pub owner: FunctionOwner,
}

impl Function {
    /// The type of this function as a value, in the type parameters it declares:
    /// where the value is used says what they are, as at a call.
    #[must_use]
    pub fn function_type(&self) -> FunctionType {
        FunctionType {
            rest: self.rest,
            required_params: self.required_params,
            is_async: self.is_async,
            ..FunctionType::new(
                self.params.iter().map(|param| param.ty).collect(),
                self.return_ty,
            )
        }
    }
}

/// The owner context of a function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FunctionOwner {
    /// Function is a module-level function.
    Module,
    /// Function is a method of a class.
    ClassMethod {
        /// Owning class.
        class: Symbol,
        /// Method name.
        method: Symbol,
    },
    /// Function is a `static` method of a class.
    ///
    /// Unlike [`FunctionOwner::ClassMethod`], a static method takes no `this`
    /// receiver: it lowers to a Rust associated function (`Class::method(..)`)
    /// resolvable via qualified access `Class.method(..)`, keeping its typed
    /// signature. It shares the constructor/method namespace only through its
    /// owning class symbol, so codegen groups it into the same inherent impl.
    ClassStaticMethod {
        /// Owning class.
        class: Symbol,
        /// Method name.
        method: Symbol,
    },
    /// Function is a constructor of a class.
    Constructor {
        /// Owning class.
        class: Symbol,
    },
}

/// A class item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Class {
    /// The name of the class.
    pub name: Symbol,
    /// Source location of the class declaration.
    pub span: Span,
    /// Whether this is a plain or dataclass-like class.
    pub kind: ClassKind,
    /// Generic type parameters declared by the class.
    pub type_params: Vec<TypeParamDef>,
    /// First base class (Python `class C(B):` / TS `class C extends B`).
    pub base: Option<Symbol>,
    /// The program base classes after the first, in declaration order
    /// (Python `class C(A, B, M):` lists `B` and `M`); empty for every
    /// TypeScript class and every single-inheritance Python class. A class's
    /// method resolution order is `crate::mro::linearize` over
    /// `base` followed by these (`docs/design/python-multiple-inheritance.md`).
    #[serde(default)]
    pub extra_bases: Vec<Symbol>,
    /// Type arguments applied to the base class.
    pub base_args: Vec<TypeId>,
    /// Fields of the class.
    pub fields: Vec<Field>,
    /// Materialized class-level fields.
    pub static_fields: Vec<StaticField>,
    /// Materialized descriptor-backed members.
    pub descriptors: Vec<Descriptor>,
    /// Optional constructor method ID.
    pub constructor: Option<ItemId>,
    /// Method IDs of the class.
    pub methods: Vec<ItemId>,
    /// Static method IDs of the class.
    ///
    /// These are lowered as associated functions (no `this` receiver) and are
    /// resolved through qualified access `Class.staticMethod(..)`. They are kept
    /// separate from [`Class::methods`] so codegen never emits a receiver for
    /// them and call-site resolution can distinguish qualified static calls
    /// from instance method calls.
    pub static_methods: Vec<ItemId>,
    /// Abstract method signatures required by this class.
    pub abstract_methods: Vec<MethodSig>,
    /// Interfaces implemented by this class, including supplied type arguments.
    pub implements: Vec<InterfaceHeritage>,
    /// Source-language class protocols with statically typed Rust mappings.
    pub protocols: Vec<ClassProtocol>,
    /// For a synthesized *statics frame*, the class whose static members it
    /// holds; `None` for every source class.
    ///
    /// A class declared inside a function whose static initializers read
    /// that function's locals is a new class at every evaluation of its
    /// declaration, with its own static fields. Its statics are then not
    /// module globals but the fields of one frame instance per evaluation
    /// (a reference class, so every holder shares it): the class value of
    /// that evaluation IS its frame, its static methods are the frame's
    /// methods, and each instance carries the frame it was constructed by.
    #[serde(default)]
    pub statics_of: Option<Symbol>,
    /// The instance methods that are also OWN properties of every instance:
    /// TypeScript arrow-valued fields no write in the program can replace,
    /// lowered as methods (`docs/design/decisions-2026-12.md`, decision F).
    #[serde(default)]
    pub own_methods: Vec<OwnMethod>,
}

/// An instance method that is an own enumerable property of every instance.
///
/// The field it came from had a place among the instance's own keys; erased
/// views list the method there, bound to the instance, and two reads of it on
/// one instance are the same function (and differ across instances), as the
/// per-instance arrow was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnMethod {
    /// The method's name, the field's name.
    pub name: Symbol,
    /// How many of the class's own [`Class::fields`] precede it in key order.
    pub position: usize,
}

impl Class {
    /// The class's program bases, first base first.
    #[must_use]
    pub fn program_bases(&self) -> Vec<Symbol> {
        self.base.iter().chain(&self.extra_bases).copied().collect()
    }
}

/// The builtin type whose values the constants of a Python `Enum` also are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PyEnumData {
    /// `int`: `enum.IntEnum`, `(int, Enum)`.
    Int,
    /// `str`: `enum.StrEnum`, `(str, Enum)`.
    Str,
}

/// The names of the class made for a Python `TypedDict` that no key's field takes.
const TYPED_DICT_MEMBERS: [&str; 10] = [
    "self",
    "smelt_order",
    "smelt_rest",
    "ordered_keys",
    "add_key",
    "as_dict",
    "take_entries",
    "joined_keys",
    "key_at",
    "item_at",
];

/// How the members of one key, or of one class, start.
const TYPED_DICT_PREFIXES: [&str; 8] = [
    "get_",
    "set_",
    "remove_",
    "has_",
    "item_of_",
    "set_item_of_",
    "remove_item_of_",
    "copy_of_",
];

/// Whether `name` is that of a member Smelt adds to the class of a Python
/// `TypedDict`. The field of a key never has such a name.
#[must_use]
pub fn is_typed_dict_member(name: &str) -> bool {
    TYPED_DICT_MEMBERS.contains(&name)
        || TYPED_DICT_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

/// The methods of a Python `TypedDict` that code without its type calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedDictMethods<Id> {
    /// `take_entries(given)`: takes the entries of a plain dictionary in place of
    /// the instance's own, and raises for one of another type.
    pub take_entries: Id,
    /// `len(instance)`.
    pub count: Id,
    /// `key_at(index)`: the key at a position.
    pub key_at: Id,
    /// `item_at(key)`: the value of a key, which raises `KeyError` for one the
    /// instance lacks.
    pub item_at: Id,
}

impl<Id: Copy> TypedDictMethods<Id> {
    /// Each method.
    pub const fn all(&self) -> [Id; 4] {
        [self.take_entries, self.count, self.key_at, self.item_at]
    }

    /// The same methods by another name, when each has one.
    pub fn try_map<Other>(
        &self,
        mut named: impl FnMut(Id) -> Option<Other>,
    ) -> Option<TypedDictMethods<Other>> {
        Some(TypedDictMethods {
            take_entries: named(self.take_entries)?,
            count: named(self.count)?,
            key_at: named(self.key_at)?,
            item_at: named(self.item_at)?,
        })
    }
}

/// A source-language class protocol selected for typed backend lowering.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum ClassProtocol {
    /// Python `__str__`: `str(x)`, `print(x)` and `f"{x}"`.
    Str {
        /// Method implementing the protocol.
        method: ItemId,
    },
    /// Python `__repr__`: `repr(x)`, `f"{x!r}"`, and the text of `x` inside a
    /// printed container (and `str(x)` when the class has no `__str__`).
    Repr {
        /// Method implementing the protocol.
        method: ItemId,
    },
    /// Python `==` of two instances, where it runs an `__eq__` or reads an
    /// attribute an instance may be without: `in`, `index`, `count`, `remove`
    /// and the `==` of a container ask it of two items that are not one object.
    Eq {
        /// The method that compares `self` to another instance, taken at the
        /// class the method is of.
        method: ItemId,
        /// The class's `__eq__` for an operand of any type, when it has one.
        written: Option<ItemId>,
    },
    /// Python `hash()` of an instance used as a key, where it is not by the
    /// fields a dataclass compares or by which object it is.
    Hash {
        /// The class's `__hash__`; `None` for one that cannot be hashed.
        method: Option<ItemId>,
    },
    /// A Python class that leaves its `__repr__` to `object`: an instance is
    /// shown as `<app.Engine object at 0x7f3c5a1b2d90>`.
    ObjectRepr {
        /// The class's qualified name after its module's (`app.Outer.Inner`).
        name: Symbol,
    },
    /// A Python `Enum`: every instance is one of the class's constants, and no
    /// two of them are equal.
    PyEnum {
        /// What each constant also is, by the value in its field `value`
        /// (`enum.IntEnum`, `enum.StrEnum`).
        also: Option<PyEnumData>,
    },
    /// A Python `NamedTuple`: an instance is a tuple of its fields, in order.
    PyNamedTuple,
    /// A Python `TypedDict`: an instance is a dictionary, whose keys are its
    /// fields. A value of no static type that holds one is a `dict`.
    PyTypedDict {
        /// The method that makes a plain dictionary with the same entries.
        as_dict: ItemId,
        /// What a dictionary of no static type and an instance do with each
        /// other. A program that holds no instance in such a slot has none.
        dynamic: Option<TypedDictMethods<ItemId>>,
    },
    /// A Python exception class: an instance can be raised, caught by an
    /// `except` naming the class or any base, and recovered from the caught
    /// exception (`docs/design/python-exceptions.md`). The class's chain is its
    /// own name and its program bases, then `builtin_base` and the builtin
    /// classes above it.
    PyException {
        /// The builtin exception class the class's topmost program base
        /// derives from (`Exception`, `ValueError`, ...).
        builtin_base: Symbol,
        /// The class's name after its module's (`app.HttpError`).
        shown: Symbol,
        /// The synthesized getter of the instance's `args`, defined on the
        /// class's topmost program base.
        args: ItemId,
        /// That of its `__context__`, in a program that names one.
        context: Option<ItemId>,
    },
}

/// A typed materialized descriptor member.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Descriptor {
    /// Bound class member name.
    pub name: Symbol,
    /// Concrete type produced by descriptor reads.
    pub read_ty: TypeId,
    /// Concrete type accepted by writes, when this is a data descriptor.
    pub write_ty: Option<TypeId>,
    /// Source-defined getter function item.
    pub getter: Option<ItemId>,
    /// Source-defined setter function item.
    pub setter: Option<ItemId>,
    /// Whether data-descriptor precedence applies.
    pub data_descriptor: bool,
    /// Whether the descriptor is bound on the constructor rather than instances.
    pub is_static: bool,
    /// Concrete descriptor instance fields used to construct static state.
    pub value_fields: Vec<DescriptorValueField>,
}

/// One concrete primitive field on a materialized descriptor instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DescriptorValueField {
    /// Descriptor object field name.
    pub name: Symbol,
    /// Concrete primitive value.
    pub value: Literal,
    /// Concrete value type.
    pub ty: TypeId,
}

/// An interface item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Interface {
    /// The name of the interface.
    pub name: Symbol,
    /// Source location of the interface declaration.
    pub span: Span,
    /// Generic type parameters declared by the interface.
    pub type_params: Vec<TypeParamDef>,
    /// Interfaces extended by this interface.
    pub extends: Vec<InterfaceHeritage>,
    /// Fields of the interface.
    pub fields: Vec<Field>,
    /// Method signatures of the interface.
    pub methods: Vec<MethodSig>,
    /// The dictionary the index signatures of the interface describe, its own or
    /// inherited: what holds the properties that are none of its `fields`.
    #[serde(default)]
    pub index: Option<TypeId>,
    /// Source facts a strict JSON entry decoder checks per property beyond its
    /// storage type (see [`FieldDecodeFacts`]). Empty when the interface was
    /// synthesized rather than declared, in which case the decoder falls back
    /// to what the storage type alone says.
    #[serde(default)]
    pub decode_facts: Vec<FieldDecodeFacts>,
}

/// What TypeScript says about one interface property that its lowered HIR type
/// no longer does.
///
/// HIR erases literal types to their primitive (`"a" | "b"` is `String`) and
/// folds `T | null`, `T | undefined` and `p?: T` into one `Optional<T>`. Those
/// erasures are fine for storage, but a strict JSON entry decoder (design
/// adapted from Bun's `--aot` `Bun.validate<T>` / typed entry checks,
/// oven-sh/bun#45631) has to answer exactly what TypeScript would: whether
/// `{"mode":"c"}` matches `mode: "a" | "b"`, and whether `null` matches
/// `p?: number`. The frontend records the answer next to the field, keyed by
/// the field's symbol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldDecodeFacts {
    /// The property this fact describes (the field's symbol).
    pub name: Symbol,
    /// Whether the property may be missing: `p?: T`, or a type that admits
    /// `undefined` (`p: T | undefined`).
    pub may_be_absent: bool,
    /// Whether the property's type admits `null` (`p: T | null`).
    pub admits_null: bool,
    /// The exact values a literal-typed property admits (`kind: "circle"`,
    /// `mode: "a" | "b"`, `flag: true`); empty when the type is not a literal
    /// union. `null`/`undefined` arms are reported through the two flags above,
    /// never here.
    pub literals: Vec<Literal>,
}

/// A lowered `extends Parent<Args...>` edge on an interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterfaceHeritage {
    /// Parent interface symbol.
    pub parent: Symbol,
    /// Type arguments supplied to the parent interface.
    pub args: Vec<TypeId>,
}

/// A generic type parameter declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeParamDef {
    /// The type parameter name.
    pub name: Symbol,
    /// Optional upper bound or structural constraint.
    pub constraint: Option<TypeId>,
    /// Optional default type argument.
    pub default: Option<TypeId>,
    /// Source location of the type parameter. For an implicit parameter, the
    /// span of the `any` annotation it replaces.
    pub span: Span,
    /// For a parameter the frontend synthesized rather than the source
    /// declared: the index of the function parameter annotated `any` it
    /// stands for (`docs/design/any-as-generic.md`). That parameter's local
    /// stays erased through MIR lowering; codegen retypes it to this
    /// parameter only where the body passes the value along without
    /// inspecting it, and drops this entry everywhere else.
    #[serde(default)]
    pub implicit_param: Option<usize>,
    /// For a parameter bounded by a callable that admits every argument list
    /// (`F extends (...args: any[]) => R`): the function type its values are
    /// read as inside the declaration, `(...args: FArgs) => FRet`, whose
    /// argument list and hole return are type parameters declared after this
    /// one (Rule B of `docs/design/variadic-callable-generics.md`). The
    /// `constraint` stays the bound as written. Codegen either lifts the pair
    /// (every `F` becomes this function type) or drops it (the parts become
    /// what the bound says), all or nothing per declaration.
    #[serde(default)]
    pub callable_view: Option<TypeId>,
}

/// A field in a class or interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Field {
    /// The name of the field.
    pub name: Symbol,
    /// The type of the field.
    pub ty: TypeId,
    /// The visibility of the field.
    pub visibility: Visibility,
    /// Whether this field is optional.
    pub optional: bool,
    /// Source location of the field.
    pub span: Span,
}

/// A typed class-level field materialized during specialization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaticField {
    /// Source member name.
    pub name: Symbol,
    /// Concrete field type.
    pub ty: TypeId,
    /// Source visibility.
    pub visibility: Visibility,
    /// Materialized primitive value, when directly representable.
    pub value: Option<Literal>,
    /// Whether the program may write the field: a source `static` field that
    /// is not `readonly`. A mutable static is LIVE storage, read with
    /// a static field read and written with a static field write (directly or
    /// through the class used as a value); a `readonly` one is the constant
    /// `value`, since TypeScript rejects every write to it.
    #[serde(default)]
    pub mutable: bool,
    /// The [`Item::MutableGlobal`] holding a mutable static's live value
    /// (initialized from `value`); `None` for a constant.
    #[serde(default)]
    pub storage: Option<ItemId>,
    /// For a static the class INHERITS (declared by an ancestor), the
    /// accessor pair through which the class reads and writes it; `storage`
    /// is then the class's own shadow value. `None` for a declared static.
    ///
    /// JavaScript resolves `Sub.x` through `Sub`'s prototype chain: `Base.x`
    /// until something writes `Sub.x`, which creates an own property of `Sub`
    /// and leaves `Base.x` alone.
    #[serde(default)]
    pub inherited: Option<InheritedStaticAccess>,
    /// Source location.
    pub span: Span,
}

/// How a class reaches a mutable static it inherits (see
/// [`StaticField::inherited`]): an own-flag, and a getter and setter over it
/// and the class's shadow storage.
///
/// ```ts
/// static get x(): T { if (own) { return shadow; } return Base.x; }
/// static set x(value: T): T { shadow = value; own = true; return value; }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InheritedStaticAccess {
    /// The [`Item::MutableGlobal`] `bool` that says whether the class has its
    /// own value yet.
    pub own: ItemId,
    /// The static method answering the inherited value or the own one.
    pub getter: ItemId,
    /// The static method storing an own value; it returns the stored value,
    /// so an assignment through it composes as an expression.
    pub setter: ItemId,
}

/// A method signature in an interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MethodSig {
    /// The name of the method.
    pub name: Symbol,
    /// The type parameters it declares that a value of its type lists as its
    /// own ([`crate::own_params`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub type_params: Vec<Symbol>,
    /// Parameters of the method.
    pub params: Vec<ParamSig>,
    /// Index of the rest parameter, if this method declares one.
    pub rest: Option<usize>,
    /// Number of leading parameters counted by JavaScript `Function.length`.
    pub required_params: Option<usize>,
    /// Return type of the method.
    pub return_ty: TypeId,
    /// The visibility of the method.
    pub visibility: Visibility,
    /// Whether this method is async.
    pub is_async: bool,
    /// Source location of the method signature.
    pub span: Span,
}

impl MethodSig {
    /// The type of this method as a value, which takes no receiver.
    #[must_use]
    pub fn function_type(&self) -> FunctionType {
        FunctionType {
            type_params: self.type_params.clone(),
            rest: self.rest,
            required_params: self.required_params,
            is_async: self.is_async,
            ..FunctionType::new(
                self.params.iter().map(|param| param.ty).collect(),
                self.return_ty,
            )
        }
    }
}

/// A parameter signature in an interface method.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamSig {
    /// The name of the parameter.
    pub name: Symbol,
    /// The type of the parameter.
    pub ty: TypeId,
    /// Source location of the parameter.
    pub span: Span,
}

/// How a mutable global's initial value is produced.
///
/// A literal is the simple case and is stored inline. Anything else — a call, a
/// constructor, an object or array literal — is an *expression* that has to run,
/// and it is represented as a synthesized nullary function item so it reaches
/// codegen through the ordinary function path and can be called from the cell's
/// lazy initializer. JavaScript module state is initialized once before any
/// consumer runs, and a `thread_local!` initializer runs once per thread on
/// first access, which is the same guarantee per generated test.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MutableGlobalInit {
    /// A literal initializer, stored inline.
    Literal(Literal),
    /// A synthesized nullary [`Item::Function`] returning the binding's
    /// initializer expression.
    Initializer(ItemId),
    /// Nothing, in Python: a name that may be read before any statement has bound
    /// it. Such a read raises `NameError`, and every binding of the name stores.
    Unbound,
    /// The binding's initializer is an expression that has not been lowered
    /// yet.
    ///
    /// The mutable-global classification pass runs before imports and function
    /// items are resolvable, so a non-literal initializer cannot be lowered
    /// there. It is lowered when the module body reaches the binding's own
    /// declaration and this is replaced with [`Self::Initializer`]. A global
    /// still `Pending` when MIR lowering runs is a compiler bug, not a source
    /// problem, and is reported as one rather than defaulted.
    Pending,
}

/// A module-level mutable binding lifted to a "mutable global".
///
/// Created by the TypeScript frontend's classification pass for a module-level
/// `let`/`var` binding that is mutated somewhere in the crate (direct
/// reassignment, `++`/`--`, or a compound assignment). Reads of the binding
/// lower to [`crate::ExprKind::GlobalGet`] and writes to
/// [`crate::ExprKind::GlobalSet`], both referencing this item's
/// [`crate::ItemId`]. MIR lowering collects these items into `Mir::globals`,
/// and codegen emits one thread-local cell per global. A non-mutated module
/// binding (a `const` included) also becomes a `MutableGlobalItem` when an item
/// body reads it and it has no folded value, so its storage is shared rather
/// than its initializer re-run per use site (the frontend's
/// `collect_class_value_globals`); other non-mutated bindings keep the existing
/// inline/const-item path.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MutableGlobalItem {
    /// The name of the binding.
    pub name: Symbol,
    /// The lowered type of the binding.
    pub ty: TypeId,
    /// How the binding's initial value is produced.
    pub init: MutableGlobalInit,
    /// The visibility of the binding (exported bindings are `Public`).
    pub visibility: Visibility,
    /// Source location of the binding declaration.
    pub span: Span,
}

/// A type alias item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeAlias {
    /// The name of the type alias.
    pub name: Symbol,
    /// Generic type parameters declared by the alias.
    pub type_params: Vec<TypeParamDef>,
    /// The aliased type.
    pub ty: TypeId,
    /// Source location of the type alias declaration.
    pub span: Span,
    /// Literal and nullish facts of the aliased TypeScript type that `ty`
    /// erased (`type Mode = "a" | "b"` lowers to `String`), so a property typed
    /// by the alias's name decodes exactly as one spelled with the union. See
    /// [`FieldDecodeFacts`]. `None` when the alias adds nothing beyond `ty`.
    #[serde(default)]
    pub decode_facts: Option<TypeDecodeFacts>,
}

/// What a TypeScript type says about nullish arms and literal values that its
/// lowered HIR type no longer does; the per-type half of [`FieldDecodeFacts`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TypeDecodeFacts {
    /// The type admits `null`.
    pub admits_null: bool,
    /// The type admits `undefined` (or `void`).
    pub admits_undefined: bool,
    /// `Some(values)` when every non-nullish arm is a literal type; `None` when
    /// any arm is a non-literal type, so no value constraint applies.
    pub literals: Option<Vec<Literal>>,
}

/// A constant item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConstItem {
    /// The name of the constant.
    pub name: Symbol,
    /// The type of the constant.
    pub ty: TypeId,
    /// The value expression ID.
    pub value: ExprId,
    /// The body containing the constant's value.
    pub body: BodyId,
    /// Source location of the constant declaration.
    pub span: Span,
}
