//! Smelt-owned model of TypeScript 7 types.
//!
//! The tsrs checker's `Type` graph lives in a per-checker arena and is only
//! valid on the thread that built it, so nothing from tsrs crosses into this
//! model. Instead every type the frontend can ask about is copied
//! into a [`TsTypeTable`] of plain owned values. Types reference each other by
//! [`TsTypeId`], which makes recursive types (`interface Node { next: Node }`)
//! finite and lets equal tsrs types share one id.
//!
//! The model is structural where TypeScript is structural (anonymous object
//! types, unions, tuples) and nominal where Rust lowering needs identity
//! (classes, interfaces, enums: [`TsTypeKind::Named`] carries the declaring
//! symbol). Types that still depend on an uninstantiated type parameter, such
//! as a conditional type inside a generic body, stay [`TsTypeKind::Deferred`]
//! with the checker's own spelling, so callers can see exactly what TypeScript
//! could not resolve rather than a guessed approximation.

#![expect(
    clippy::exhaustive_structs,
    clippy::exhaustive_enums,
    reason = "plain data built by the checker bridge (another crate) and read by the frontend; classifiers must break on a new TypeScript type kind rather than fall into a wildcard"
)]

use std::collections::HashMap;

use crate::Absences;

/// Index of a type in a [`TsTypeTable`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct TsTypeId(u32);

impl TsTypeId {
    /// Returns the table index of this id.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// One resolved TypeScript type.
#[derive(Clone, PartialEq, Debug)]
pub struct TsType {
    /// The structure of the type.
    pub kind: TsTypeKind,
    /// The checker's own spelling (`typeToString`), as `tsc` prints it in hovers and baselines.
    ///
    /// `None` when the analysis was asked to omit spellings: lowering reads
    /// only [`Self::kind`] and [`Self::alias`], and printing every interned type
    /// costs time proportional to the type's size for each of them.
    pub display: Option<String>,
    /// The type alias this type was written through (`HandlerResponse<any>`), if any.
    ///
    /// A consumer that re-spells the type in source form uses the alias name
    /// to stay identical to what the source would have written.
    pub alias: Option<TsAlias>,
}

impl TsType {
    /// Whether a call that answers this type answers no value.
    #[must_use]
    pub const fn is_nothing(&self) -> bool {
        matches!(
            self.kind,
            TsTypeKind::Void | TsTypeKind::Undefined | TsTypeKind::Never
        )
    }
}

/// A type alias reference: the alias symbol and its type arguments.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TsAlias {
    /// The declaring `type` alias.
    pub symbol: TsSymbolRef,
    /// Type arguments the alias was instantiated with.
    pub type_arguments: Vec<TsTypeId>,
}

/// Structure of a [`TsType`].
#[derive(Clone, PartialEq, Debug)]
pub enum TsTypeKind {
    /// `any`.
    Any,
    /// `unknown`.
    Unknown,
    /// `never`.
    Never,
    /// `void`.
    Void,
    /// `undefined`.
    Undefined,
    /// `null`.
    Null,
    /// `string`.
    String,
    /// `number`.
    Number,
    /// `boolean` (the checker's `true | false` union).
    Boolean,
    /// `bigint`.
    BigInt,
    /// `symbol`.
    Symbol,
    /// The non-primitive `object` type.
    NonPrimitive,
    /// A string literal type such as `"yes"`.
    StringLiteral(String),
    /// A number literal type such as `0`.
    NumberLiteral(f64),
    /// `true` or `false`.
    BooleanLiteral(bool),
    /// A bigint literal type, in source spelling without the `n` suffix.
    BigIntLiteral(String),
    /// A `unique symbol` type.
    UniqueSymbol,
    /// A member of an enum; `value` is its literal type.
    EnumMember {
        /// The enum declaring this member.
        enum_symbol: TsSymbolRef,
        /// The member's literal value type.
        value: TsTypeId,
    },
    /// A union; for an enum type `enum_symbol` names the enum.
    Union {
        /// Union members, in checker order.
        members: Vec<TsTypeId>,
        /// The enum this union is the type of, if any.
        enum_symbol: Option<TsSymbolRef>,
    },
    /// An intersection.
    Intersection(Vec<TsTypeId>),
    /// A type parameter that is still free at this location.
    TypeParameter {
        /// Source name of the parameter (for the polymorphic `this` type, the class name).
        name: String,
        /// The declared constraint, if any (for `this`, the enclosing class or interface).
        constraint: Option<TsTypeId>,
        /// Whether this is TypeScript's polymorphic `this` type.
        is_this: bool,
    },
    /// `T[]` / `Array<T>`, or `readonly T[]` when `readonly` is set.
    Array {
        /// Element type.
        element: TsTypeId,
        /// Whether this is `ReadonlyArray<T>`.
        readonly: bool,
    },
    /// A tuple type.
    Tuple {
        /// Elements in order.
        elements: Vec<TsTupleElement>,
        /// Whether this is a `readonly [...]` tuple.
        readonly: bool,
        /// Whether the program can tell two names of one such tuple from two
        /// tuples: it writes to it, compares it by identity or indexes it by a
        /// computed number, at this type or where its values go
        /// ([`crate::TsTypeFacts::tuple_is_shared`]).
        shared: bool,
    },
    /// A class or interface type, with its type arguments (the implicit
    /// `this` argument is not included).
    Named {
        /// The declaring class or interface.
        symbol: TsSymbolRef,
        /// Instantiated type arguments, one per declared type parameter.
        type_arguments: Vec<TsTypeId>,
        /// Call signatures of a callable interface (`interface F { (x: T): R }`);
        /// empty for every other class or interface. The one part of a named
        /// type's structure the facts expand, because a call through a value
        /// of the type is typed by them alone.
        call_signatures: Vec<TsSignature>,
    },
    /// An anonymous, mapped or object-literal type, expanded to its resolved members.
    Object(TsObjectType),
    /// A type the checker keeps unevaluated because it still depends on a free type parameter.
    Deferred(TsDeferredKind),
    /// A structural type nested deeper than the expansion limit (or one the
    /// converter cannot classify); only `display`, when spelled, describes it. Never a slot
    /// still being converted, which the table keeps as a separate state.
    Truncated,
}

/// Element of a [`TsTypeKind::Tuple`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TsTupleElement {
    /// Element type (for rest elements, the element type of the rest array).
    pub ty: TsTypeId,
    /// How the element participates in the tuple's length.
    pub kind: TsTupleElementKind,
}

/// Arity role of a tuple element.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TsTupleElementKind {
    /// `T`.
    Required,
    /// `T?`.
    Optional,
    /// `...T[]`.
    Rest,
    /// `...T` where `T` is itself a tuple-like type parameter.
    Variadic,
}

/// Members of a structural object type.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct TsObjectType {
    /// The symbol behind the type (`typeof Foo`, a function, an object literal), if any.
    pub symbol: Option<TsSymbolRef>,
    /// Properties in declaration order; those of an object literal in the order its
    /// value has them.
    pub properties: Vec<TsProperty>,
    /// Whether a value may have them in another order (`{ ...a, k: 1 }` where `a` may
    /// have `k`, or a key that is a number).
    pub keys_vary: bool,
    /// Call signatures.
    pub call_signatures: Vec<TsSignature>,
    /// Construct signatures.
    pub construct_signatures: Vec<TsSignature>,
    /// Index signatures.
    pub index_signatures: Vec<TsIndexSignature>,
}

/// A property of an object type.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TsProperty {
    /// Property name. A symbol-keyed property is `__@<symbol>@<id>`
    /// (`__@iterator@54` for `[Symbol.iterator]`), TypeScript's spelling.
    pub name: String,
    /// Property type (without the `undefined` that optionality adds).
    pub ty: TsTypeId,
    /// Whether the property is optional (`a?: T`).
    pub optional: bool,
    /// Whether a value can lack the property although its type requires it
    /// ([`crate::TsTypeFacts::member_may_be_missing`]).
    pub may_be_missing: bool,
    /// Whether the property is readonly.
    pub readonly: bool,
}

impl TsProperty {
    /// Whether an object of the type can be without the property: one that is
    /// optional, or one that a value lacks all the same.
    #[must_use]
    pub const fn can_be_absent(&self) -> bool {
        self.optional || self.may_be_missing
    }
}

/// A call or construct signature.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TsSignature {
    /// Free type parameters of the signature.
    pub type_parameters: Vec<TsTypeId>,
    /// Parameters in order; a rest parameter is last.
    pub parameters: Vec<TsParameter>,
    /// Number of leading parameters a caller must pass.
    pub min_argument_count: usize,
    /// Whether the last parameter is a rest parameter.
    pub has_rest: bool,
    /// Return type.
    pub return_type: TsTypeId,
}

/// A signature parameter.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TsParameter {
    /// Parameter name.
    pub name: String,
    /// Parameter type; for a rest parameter, the array type.
    pub ty: TsTypeId,
}

/// An index signature such as `[key: string]: T`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TsIndexSignature {
    /// Key type (`string`, `number`, `symbol` or a template literal).
    pub key: TsTypeId,
    /// Value type.
    pub value: TsTypeId,
    /// Whether the signature is readonly.
    pub readonly: bool,
}

/// An unevaluated generic type operator.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TsDeferredKind {
    /// `T extends U ? X : Y`.
    Conditional,
    /// `T[K]`.
    IndexedAccess,
    /// `keyof T`, with the `T`.
    Index(TsTypeId),
    /// A template literal type with a free type parameter.
    TemplateLiteral,
    /// `Uppercase<T>` and the other intrinsic string mappings.
    StringMapping,
    /// A substitution type the checker introduces for constrained type variables.
    Substitution,
}

/// Identity of a declared symbol.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct TsSymbolRef {
    /// Local name (`Map`, `Point`).
    pub name: String,
    /// Fully qualified name as the checker spells it (`"src/geo".Point`).
    pub qualified_name: String,
    /// Where the first declaration lives; `None` for checker-synthesized symbols.
    pub declaration: Option<TsLocation>,
}

impl TsSymbolRef {
    /// The checker's internal name for the symbol of an object literal's type.
    const OBJECT_LITERAL: &str = "\u{7f}object";

    /// Whether this is the symbol of an object literal, so the type behind it
    /// is the one inferred from the literal and not one the program declares.
    #[must_use]
    pub fn is_object_literal(&self) -> bool {
        self.name == Self::OBJECT_LITERAL
    }
}

/// A source range in one of the analysed files or a bundled lib file.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct TsLocation {
    /// File path as the program knows it.
    pub file: String,
    /// Byte offset of the first token.
    pub start: u32,
    /// Byte offset one past the end.
    pub end: u32,
}

/// One slot of a [`TsTypeTable`].
#[derive(Clone, Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "a pending slot is transient and becomes a filled one; boxing would add an allocation per type"
)]
enum Slot {
    /// Handed out by [`TsTypeTable::reserve`] and not filled yet.
    ///
    /// Distinct from [`TsTypeKind::Truncated`] (a type cut off at the
    /// expansion limit): a pending slot is a builder state that must not
    /// survive conversion, and readers never see one.
    Pending,
    /// A converted type.
    Filled(TsType),
}

/// Arena of resolved types.
#[derive(Clone, Debug, Default)]
pub struct TsTypeTable {
    /// Types indexed by [`TsTypeId`].
    types: Vec<Slot>,
    /// The unions an unchecked absent value reaches
    /// ([`Self::unchecked_absences`]).
    unchecked: HashMap<TsTypeId, Absences>,
}

impl TsTypeTable {
    /// Returns the type stored under `id`, or `None` for an id from another
    /// table (or a slot still being converted).
    #[must_use]
    pub fn get(&self, id: TsTypeId) -> Option<&TsType> {
        match self.types.get(usize::try_from(id.0).ok()?)? {
            Slot::Filled(ty) => Some(ty),
            Slot::Pending => None,
        }
    }

    /// Whether every reserved slot has been filled.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.types
            .iter()
            .all(|slot| matches!(slot, Slot::Filled(_)))
    }

    /// Number of stored types.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.types.len()
    }

    /// Whether the table is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.types.is_empty()
    }

    /// Reserves a slot for a type whose structure is filled in later, so that
    /// recursive references can point at it while it is being converted.
    ///
    /// Builder API for the checker bridge (`smelt-ts-types`); consumers only read.
    pub fn reserve(&mut self) -> TsTypeId {
        let id = TsTypeId(u32::try_from(self.types.len()).unwrap_or(u32::MAX));
        self.types.push(Slot::Pending);
        id
    }

    /// Fills a slot handed out by [`Self::reserve`].
    ///
    /// # Panics
    ///
    /// When `id` was not reserved by this table or its slot is already
    /// filled: both are converter bugs that would otherwise silently leave a
    /// wrong or missing type behind.
    pub fn fill(&mut self, id: TsTypeId, ty: TsType) {
        let slot = usize::try_from(id.0)
            .ok()
            .and_then(|index| self.types.get_mut(index));
        assert!(
            matches!(slot, Some(Slot::Pending)),
            "TsTypeTable::fill: {id:?} is not a pending slot of this table"
        );
        if let Some(pending) = slot {
            *pending = Slot::Filled(ty);
        }
    }

    /// Marks the tuple type `id` shared ([`TsTypeKind::Tuple`]).
    ///
    /// Builder API for the checker bridge (`smelt-ts-types`); consumers only read.
    pub fn mark_shared(&mut self, id: TsTypeId) {
        let slot = usize::try_from(id.0)
            .ok()
            .and_then(|index| self.types.get_mut(index));
        if let Some(Slot::Filled(TsType {
            kind: TsTypeKind::Tuple { shared, .. },
            ..
        })) = slot
        {
            *shared = true;
        }
    }

    /// Records that the union `id` can hold `given` past what the program says,
    /// and adds the arms `absent` for those of them it does not name.
    ///
    /// Builder API for the checker bridge (`smelt-ts-types`); consumers only read.
    pub fn add_unchecked_arms(
        &mut self,
        id: TsTypeId,
        given: Absences,
        absent: impl IntoIterator<Item = TsTypeId>,
    ) {
        let slot = usize::try_from(id.0)
            .ok()
            .and_then(|index| self.types.get_mut(index));
        if let Some(Slot::Filled(TsType {
            kind: TsTypeKind::Union { members, .. },
            ..
        })) = slot
        {
            members.extend(absent);
            self.unchecked.insert(id, given);
        }
    }

    /// The absent values the union `id` can hold through `any`
    /// (`{ v: null as any }` in a slot `{ v: string | number[] }`), whether
    /// or not the program names them.
    #[must_use]
    pub fn unchecked_absences(&self, id: TsTypeId) -> Absences {
        self.unchecked.get(&id).copied().unwrap_or_default()
    }

    /// Marks the properties of the object type `id` that `is_missing` names as
    /// ones a value can lack ([`TsProperty::may_be_missing`]).
    ///
    /// Builder API for the checker bridge (`smelt-ts-types`); consumers only read.
    pub fn mark_missing(&mut self, id: TsTypeId, is_missing: impl Fn(&str) -> bool) {
        let slot = usize::try_from(id.0)
            .ok()
            .and_then(|index| self.types.get_mut(index));
        if let Some(Slot::Filled(TsType {
            kind: TsTypeKind::Object(object),
            ..
        })) = slot
        {
            for property in &mut object.properties {
                property.may_be_missing |= is_missing(&property.name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! The reserve/fill builder protocol of [`TsTypeTable`].

    use super::{TsType, TsTypeId, TsTypeKind, TsTypeTable};

    /// A filled `string` type.
    fn string_type() -> TsType {
        TsType {
            kind: TsTypeKind::String,
            display: Some("string".to_owned()),
            alias: None,
        }
    }

    #[test]
    fn a_pending_slot_is_not_a_truncated_type() {
        let mut table = TsTypeTable::default();
        let id = table.reserve();
        assert!(
            table.get(id).is_none(),
            "a pending slot reads as absent, not as Truncated"
        );
        assert!(!table.is_complete());
        table.fill(id, string_type());
        assert_eq!(table.get(id).map(|ty| &ty.kind), Some(&TsTypeKind::String));
        assert!(table.is_complete());
    }

    #[test]
    #[should_panic(expected = "not a pending slot")]
    fn filling_an_unreserved_id_fails_loudly() {
        let mut table = TsTypeTable::default();
        table.fill(TsTypeId(3), string_type());
    }

    #[test]
    #[should_panic(expected = "not a pending slot")]
    fn filling_a_slot_twice_fails_loudly() {
        let mut table = TsTypeTable::default();
        let id = table.reserve();
        table.fill(id, string_type());
        table.fill(id, string_type());
    }
}
