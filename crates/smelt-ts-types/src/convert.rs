//! Conversion of tsrs checker types into the owned [`crate::model`].
//!
//! The converter walks a checker `Type` and its constituents once, interning
//! each tsrs type by pointer identity so a type shared by many expressions (or
//! reached recursively through its own members) gets a single [`TsTypeId`].
//! A slot is reserved *before* a type's members are converted, which is what
//! makes self-referential types terminate.
//!
//! Classification follows TypeScript's own flag order: intrinsic and literal
//! flags first, then unions (where `boolean` and enum types live), then object
//! types split into arrays, tuples, nominal class/interface references and
//! structural objects. Only structural objects are expanded member by member;
//! nominal types are referenced by symbol plus type arguments, as a hand-ported
//! Rust crate would reference a struct by name. Anonymous types that keep
//! instantiating new anonymous types (`type F<T> = { next: F<[T]> }`) stop at
//! [`MAX_STRUCTURAL_DEPTH`] with [`TsTypeKind::Truncated`]. Depth alone does not
//! bound the work: each instantiation of a recursive conditional type is a new
//! type, so a branching one is exponential in that depth, and every root also has
//! [`STRUCTURAL_EXPANSION_BUDGET`] deep expansions before it truncates the same way.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the converter is driven from the crate root and the span walk"
)]

use std::collections::{HashMap, HashSet};

use tsrs_ast::{self as ast, Symbol, SymbolFlags};
use tsrs_checker::{
    Checker, ElementFlags, LiteralValue, ObjectFlags, Signature, SignatureKind, Type, TypeFlags,
};
use tsrs_core::P;

use crate::Spellings;
use crate::key_order::written_order;
use crate::missing_members::{Member, declared_members};
use crate::unchecked_unions::{Arms, present_arms};
use crate::unchecked_values::absences_of;
use smelt_ts_model::Absences;
use smelt_ts_model::model::{
    TsAlias, TsDeferredKind, TsIndexSignature, TsLocation, TsObjectType, TsParameter, TsProperty,
    TsSignature, TsSymbolRef, TsTupleElement, TsTupleElementKind, TsType, TsTypeId, TsTypeKind,
    TsTypeTable,
};

/// Structural nesting beyond which object types are recorded as [`TsTypeKind::Truncated`].
const MAX_STRUCTURAL_DEPTH: usize = 24;

/// Object types one root type may expand below [`BUDGETED_DEPTH`] before the rest
/// are recorded as [`TsTypeKind::Truncated`].
const STRUCTURAL_EXPANSION_BUDGET: usize = 256;

/// The nesting the budget starts at: a type wide near its root is an ordinary
/// declaration, and only depth multiplies.
const BUDGETED_DEPTH: usize = 6;

/// Intrinsic flags and the model kind each one maps to, checked in order.
const INTRINSICS: [(TypeFlags, TsTypeKind); 12] = [
    (TypeFlags::Any, TsTypeKind::Any),
    (TypeFlags::Unknown, TsTypeKind::Unknown),
    (TypeFlags::Never, TsTypeKind::Never),
    (TypeFlags::Void, TsTypeKind::Void),
    (TypeFlags::Undefined, TsTypeKind::Undefined),
    (TypeFlags::Null, TsTypeKind::Null),
    (TypeFlags::String, TsTypeKind::String),
    (TypeFlags::Number, TsTypeKind::Number),
    (TypeFlags::Boolean, TsTypeKind::Boolean),
    (TypeFlags::BigInt, TsTypeKind::BigInt),
    (TypeFlags::ESSymbol, TsTypeKind::Symbol),
    (TypeFlags::NonPrimitive, TsTypeKind::NonPrimitive),
];

/// Deferred generic operators and the model kind each one maps to.
const DEFERRED: [(TypeFlags, TsDeferredKind); 5] = [
    (TypeFlags::Conditional, TsDeferredKind::Conditional),
    (TypeFlags::IndexedAccess, TsDeferredKind::IndexedAccess),
    (TypeFlags::TemplateLiteral, TsDeferredKind::TemplateLiteral),
    (TypeFlags::StringMapping, TsDeferredKind::StringMapping),
    (TypeFlags::Substitution, TsDeferredKind::Substitution),
];

/// The type `NoInfer<T>` stands for, `T`, when `ty` is one.
///
/// `NoInfer<T>` only blocks inference from the position it is written at;
/// every value of it is a value of `T` and every `T` is one of it. The
/// checker keeps it as a substitution type whose constraint is `unknown`
/// (`isNoInferType` in the checker), which the model would otherwise only
/// see as an unevaluated operator, losing `T` itself. Other substitution
/// types (a type variable narrowed by a conditional branch) keep their kind.
fn no_infer_base(ty: P<Type>) -> Option<P<Type>> {
    if !ty.flags().intersects(TypeFlags::Substitution) {
        return None;
    }
    let substitution = ty.as_substitution_type();
    substitution
        .subst_constraint()
        .is_some_and(|constraint| constraint.flags().intersects(TypeFlags::Unknown))
        .then(|| substitution.base_type())
        .flatten()
}

/// Converts checker types into a [`TsTypeTable`].
pub(crate) struct Converter<'checker> {
    /// The single program checker every type came from.
    checker: &'checker mut Checker,
    /// Output arena.
    table: TsTypeTable,
    /// tsrs type → interned id.
    seen: HashMap<P<Type>, TsTypeId>,
    /// Current structural expansion depth.
    depth: usize,
    /// Expansions left for the root being converted.
    budget: usize,
    /// Whether each type records its `typeToString` spelling.
    spellings: Spellings,
}

impl<'checker> Converter<'checker> {
    /// Creates a converter over `checker`.
    pub(crate) fn new(checker: &'checker mut Checker, spellings: Spellings) -> Self {
        Self {
            checker,
            table: TsTypeTable::default(),
            seen: HashMap::new(),
            depth: 0,
            budget: 0,
            spellings,
        }
    }

    /// Gives mutable access to the checker for queries outside conversion.
    pub(crate) const fn checker(&mut self) -> &mut Checker {
        self.checker
    }

    /// The kind of an already converted type, while conversion is still running.
    pub(crate) fn kind_of_converted(&self, id: TsTypeId) -> Option<&TsTypeKind> {
        self.table.get(id).map(|ty| &ty.kind)
    }

    /// Finishes conversion and returns the table.
    ///
    /// Every [`Self::convert`] fills the slot it reserves before returning, so
    /// no slot is left pending.
    pub(crate) fn finish(self) -> TsTypeTable {
        debug_assert!(
            self.table.is_complete(),
            "a reserved type slot was never filled"
        );
        self.table
    }

    /// Marks the converted tuple types of `shared`.
    pub(crate) fn mark_shared(&mut self, shared: &HashSet<P<Type>>) {
        for ty in shared {
            if let Some(&id) = self.seen.get(ty) {
                self.table.mark_shared(id);
            }
        }
    }

    /// Adds to every converted union of `unions` the absent values it is given.
    pub(crate) fn add_absences(&mut self, unions: &HashMap<Arms, Absences>) {
        if unions.is_empty() {
            return;
        }
        let null = self.intrinsic(TsTypeKind::Null);
        let undefined = self.intrinsic(TsTypeKind::Undefined);
        for (&ty, &id) in &self.seen {
            let Some(&given) = present_arms(ty).and_then(|arms| unions.get(&arms)) else {
                continue;
            };
            let added = given.without(absences_of(ty));
            let arms = [(added.undefined, undefined), (added.null, null)];
            self.table.add_unchecked_arms(
                id,
                given,
                arms.into_iter()
                    .filter_map(|(gone, arm)| gone.then_some(arm)),
            );
        }
    }

    /// A type of `kind` the checker is not asked about.
    fn intrinsic(&mut self, kind: TsTypeKind) -> TsTypeId {
        let id = self.table.reserve();
        self.table.fill(
            id,
            TsType {
                kind,
                display: None,
                alias: None,
            },
        );
        id
    }

    /// Every type converted so far.
    pub(crate) fn converted_types(&self) -> impl Iterator<Item = P<Type>> {
        self.seen.keys().copied()
    }

    /// Marks, in every converted object type, the properties one of `members`
    /// declares: a value can lack those. A property a mapped type takes over
    /// (`Pick<Options, "tags">`) keeps the declaration it is made from.
    pub(crate) fn mark_missing(&mut self, members: &HashSet<Member>) {
        for (&ty, &id) in &self.seen {
            if !ty.flags().intersects(TypeFlags::Object) {
                continue;
            }
            let expanded = matches!(
                self.table.get(id).map(|converted| &converted.kind),
                Some(TsTypeKind::Object(object)) if !object.properties.is_empty()
            );
            if !expanded {
                continue;
            }
            let missing = self
                .checker
                .get_properties_of_type_exported(ty)
                .iter()
                .filter(|property| {
                    declared_members(**property).any(|member| members.contains(&member))
                })
                .map(|property| model_property_name(property.name()))
                .collect::<HashSet<_>>();
            if !missing.is_empty() {
                self.table.mark_missing(id, |name| missing.contains(name));
            }
        }
    }

    /// Runs `expand` one structural level deeper, or returns `None` at
    /// [`MAX_STRUCTURAL_DEPTH`] or with the root's budget spent. The depth is
    /// restored however `expand` returns.
    fn nested<T>(&mut self, expand: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let deep = self.depth >= BUDGETED_DEPTH;
        if self.depth >= MAX_STRUCTURAL_DEPTH || (deep && self.budget == 0) {
            return None;
        }
        if deep {
            self.budget = self.budget.saturating_sub(1);
        }
        self.depth = self.depth.saturating_add(1);
        let expanded = expand(self);
        self.depth = self.depth.saturating_sub(1);
        Some(expanded)
    }

    /// A mutable array of the already converted `element`, a type the checker
    /// has no node for (the join of an evolving array's reads, see
    /// `walk::joined_evolved_array`).
    pub(crate) fn array_of(&mut self, element: TsTypeId) -> TsTypeId {
        let id = self.table.reserve();
        self.table.fill(
            id,
            TsType {
                kind: TsTypeKind::Array {
                    element,
                    readonly: false,
                },
                display: None,
                alias: None,
            },
        );
        id
    }

    /// A synthesized function type with exactly `signature` as its call
    /// signature, `(..) => R`, the shape the checker gives a function value.
    pub(crate) fn function_of(&mut self, signature: P<Signature>) -> TsTypeId {
        self.budget = STRUCTURAL_EXPANSION_BUDGET;
        let converted = self.signature(signature);
        let id = self.table.reserve();
        self.table.fill(
            id,
            TsType {
                kind: TsTypeKind::Object(TsObjectType {
                    call_signatures: vec![converted],
                    ..TsObjectType::default()
                }),
                display: None,
                alias: None,
            },
        );
        id
    }

    /// Converts `ty` as a root the span walk asked about, with a fresh budget.
    pub(crate) fn convert_root(&mut self, ty: P<Type>) -> TsTypeId {
        self.budget = STRUCTURAL_EXPANSION_BUDGET;
        self.convert(ty)
    }

    /// Converts `ty`, returning its interned id.
    pub(crate) fn convert(&mut self, ty: P<Type>) -> TsTypeId {
        if let Some(&id) = self.seen.get(&ty) {
            return id;
        }
        if let Some(base) = no_infer_base(ty) {
            let id = self.convert(base);
            self.seen.insert(ty, id);
            return id;
        }
        let id = self.table.reserve();
        self.seen.insert(ty, id);
        let display = (self.spellings == Spellings::Recorded)
            .then(|| self.checker.type_to_string_exported(ty));
        let kind = self.kind_of(ty);
        let alias = self.alias_of(ty);
        self.table.fill(
            id,
            TsType {
                kind,
                display,
                alias,
            },
        );
        id
    }

    /// The type alias `ty` was written through, with converted arguments.
    fn alias_of(&mut self, ty: P<Type>) -> Option<TsAlias> {
        let alias = ty.alias()?;
        let symbol = alias.symbol()?;
        let type_arguments = alias
            .type_arguments()
            .iter()
            .map(|&argument| self.convert(argument))
            .collect();
        Some(TsAlias {
            symbol: self.symbol_ref(symbol),
            type_arguments,
        })
    }

    /// Classifies `ty` and converts its constituents.
    fn kind_of(&mut self, ty: P<Type>) -> TsTypeKind {
        let flags = ty.flags();
        if let Some((_, kind)) = INTRINSICS.iter().find(|(flag, _)| flags.intersects(*flag)) {
            return kind.clone();
        }
        if flags.intersects(TypeFlags::EnumLiteral) && !flags.intersects(TypeFlags::Union) {
            return self.enum_member_kind(ty);
        }
        if let Some(literal) = literal_kind(ty) {
            return literal;
        }
        if flags.intersects(TypeFlags::UniqueESSymbol) {
            return TsTypeKind::UniqueSymbol;
        }
        if flags.intersects(TypeFlags::UnionOrIntersection) {
            return self.union_or_intersection_kind(ty);
        }
        if flags.intersects(TypeFlags::TypeParameter) {
            return self.type_parameter_kind(ty);
        }
        if flags.intersects(TypeFlags::Object) {
            return self.object_kind(ty);
        }
        if flags.intersects(TypeFlags::Index) {
            let of = ty.as_index_type().target();
            return of.map_or(TsTypeKind::Truncated, |own| {
                TsTypeKind::Deferred(TsDeferredKind::Index(self.convert(own)))
            });
        }
        DEFERRED
            .iter()
            .find(|(flag, _)| flags.intersects(*flag))
            .map_or(TsTypeKind::Truncated, |(_, kind)| {
                TsTypeKind::Deferred(*kind)
            })
    }

    /// An enum member: its literal value plus the declaring enum.
    ///
    /// Members of a computed (non-literal) enum carry no literal value; the
    /// checker types them as `number`, so the value slot is `number` too.
    fn enum_member_kind(&mut self, ty: P<Type>) -> TsTypeKind {
        let (value_kind, display) = literal_kind_and_display(ty)
            .unwrap_or_else(|| (TsTypeKind::Number, "number".to_owned()));
        let parent = ty
            .symbol()
            .and_then(|member| self.checker.get_parent_of_symbol_exported(member));
        let Some(enum_declaration) = parent else {
            return value_kind;
        };
        let enum_symbol = self.symbol_ref(enum_declaration);
        let value = self.table.reserve();
        let spelled = (self.spellings == Spellings::Recorded).then_some(display);
        self.table.fill(
            value,
            TsType {
                kind: value_kind,
                display: spelled,
                alias: None,
            },
        );
        TsTypeKind::EnumMember { enum_symbol, value }
    }

    /// A union (possibly an enum type) or an intersection.
    fn union_or_intersection_kind(&mut self, ty: P<Type>) -> TsTypeKind {
        let members: Vec<TsTypeId> = ty
            .types()
            .iter()
            .map(|&member| self.convert(member))
            .collect();
        if !ty.flags().intersects(TypeFlags::Union) {
            return TsTypeKind::Intersection(members);
        }
        let enum_symbol = ty
            .symbol()
            .filter(|symbol| symbol.flags().intersects(SymbolFlags::Enum))
            .map(|symbol| self.symbol_ref(symbol));
        TsTypeKind::Union {
            members,
            enum_symbol,
        }
    }

    /// A free type parameter with its constraint.
    fn type_parameter_kind(&mut self, ty: P<Type>) -> TsTypeKind {
        let name = ty
            .symbol()
            .map_or_else(String::new, |symbol| symbol.name().to_owned());
        let constraint = self
            .checker
            .get_constraint_of_type_parameter_exported(ty)
            .map(|constraint| self.convert(constraint));
        let is_this = ty.as_type_parameter().is_this_type();
        TsTypeKind::TypeParameter {
            name,
            constraint,
            is_this,
        }
    }

    /// Arrays, tuples, nominal references and structural objects.
    fn object_kind(&mut self, ty: P<Type>) -> TsTypeKind {
        if self.checker.is_array_type_exported(ty) {
            let readonly = ty
                .target()
                .and_then(|target| target.symbol())
                .is_some_and(|symbol| symbol.name() == "ReadonlyArray");
            let element = self.type_arguments(ty, 1).first().copied();
            return element.map_or(TsTypeKind::Truncated, |id| TsTypeKind::Array {
                element: id,
                readonly,
            });
        }
        if tsrs_checker::is_tuple_type_exported(ty) {
            return self.tuple_kind(ty);
        }
        if ty
            .object_flags()
            .intersects(ObjectFlags::ClassOrInterface | ObjectFlags::Reference)
            && let Some(kind) = self.named_kind(ty)
        {
            return kind;
        }
        self.structural_kind(ty)
    }

    /// A tuple reference: element types paired with their arity flags.
    fn tuple_kind(&mut self, ty: P<Type>) -> TsTypeKind {
        let Some(target) = ty.target() else {
            return TsTypeKind::Truncated;
        };
        let tuple = target.as_tuple_type();
        let flags = tuple.element_flags();
        let arguments = self.type_arguments(ty, flags.len());
        let elements = arguments
            .into_iter()
            .zip(flags)
            .map(|(element, flag)| TsTupleElement {
                ty: element,
                kind: element_kind(flag),
            })
            .collect();
        TsTypeKind::Tuple {
            elements,
            readonly: tuple.is_readonly(),
            shared: false,
        }
    }

    /// A class or interface, referenced nominally by its declaring symbol.
    fn named_kind(&mut self, ty: P<Type>) -> Option<TsTypeKind> {
        let target = ty.target().unwrap_or(ty);
        let declared = target.symbol()?;
        if !declared
            .flags()
            .intersects(SymbolFlags::Class | SymbolFlags::Interface)
        {
            return None;
        }
        let arity = target
            .try_as_interface_type()
            .map_or(0, |interface| interface.type_parameters().len());
        let type_arguments = self.type_arguments(ty, arity);
        // A callable interface is called through these; an interface whose
        // signatures cannot be expanded here (the depth budget) reports none.
        let call_signatures = self
            .nested(|converter| converter.signatures(ty, SignatureKind::Call))
            .unwrap_or_default();
        Some(TsTypeKind::Named {
            symbol: self.symbol_ref(declared),
            type_arguments,
            call_signatures,
        })
    }

    /// The first `arity` type arguments of a reference, dropping the implicit `this` argument.
    ///
    /// Only `ObjectFlags::Reference` types carry type arguments; like
    /// TypeScript's `getTypeArguments`, the checker asserts on anything else
    /// (a non-generic class or interface is its own declared type).
    fn type_arguments(&mut self, ty: P<Type>, arity: usize) -> Vec<TsTypeId> {
        if !ty.object_flags().intersects(ObjectFlags::Reference) {
            return Vec::new();
        }
        let arguments = self.checker.get_type_arguments_exported(ty);
        arguments
            .iter()
            .take(arity)
            .map(|&argument| self.convert(argument))
            .collect()
    }

    /// An anonymous, mapped or object-literal type, expanded to its members.
    fn structural_kind(&mut self, ty: P<Type>) -> TsTypeKind {
        self.nested(|converter| {
            let (properties, keys_vary) = converter.properties(ty);
            TsTypeKind::Object(TsObjectType {
                symbol: ty.symbol().map(|symbol| converter.symbol_ref(symbol)),
                properties,
                keys_vary,
                call_signatures: converter.signatures(ty, SignatureKind::Call),
                construct_signatures: converter.signatures(ty, SignatureKind::Construct),
                index_signatures: converter.index_signatures(ty),
            })
        })
        .unwrap_or(TsTypeKind::Truncated)
    }

    /// Resolved properties of a structural type, and [`TsObjectType::keys_vary`].
    fn properties(&mut self, ty: P<Type>) -> (Vec<TsProperty>, bool) {
        let symbols = self.checker.get_properties_of_type_exported(ty);
        let written = written_order(self.checker, ty, symbols);
        let properties = written
            .properties
            .into_iter()
            .map(|symbol| self.property(symbol))
            .collect();
        (properties, written.vary)
    }

    /// One property: its type and modifiers.
    ///
    /// Without `exactOptionalPropertyTypes`, TypeScript types an optional
    /// member `a?: T` as `T | undefined`, and `a?: T | undefined` is the same
    /// type. The model records optionality once, in [`TsProperty::optional`],
    /// and strips that `undefined` from the type, so lowering sees `T` plus the
    /// flag (Rust's `Option<T>`) instead of a two-armed union.
    fn property(&mut self, symbol: P<Symbol>) -> TsProperty {
        let optional = symbol.flags().intersects(SymbolFlags::Optional);
        let mut property_ty = self.checker.get_type_of_symbol_exported(symbol);
        if optional {
            property_ty = self
                .checker
                .remove_missing_or_undefined_type_exported(property_ty);
        }
        TsProperty {
            name: model_property_name(symbol.name()),
            ty: self.convert(property_ty),
            optional,
            may_be_missing: false,
            readonly: self.checker.is_readonly_symbol_exported(symbol),
        }
    }

    /// Call or construct signatures of `ty`.
    fn signatures(&mut self, ty: P<Type>, kind: SignatureKind) -> Vec<TsSignature> {
        let signatures = self.checker.get_signatures_of_type_exported(ty, kind);
        signatures
            .iter()
            .map(|&signature| self.signature(signature))
            .collect()
    }

    /// Converts `signature` with a budget of its own.
    pub(crate) fn signature_root(&mut self, signature: P<Signature>) -> TsSignature {
        self.budget = STRUCTURAL_EXPANSION_BUDGET;
        self.signature(signature)
    }

    /// Converts `signature`, a rest parameter of a fixed tuple type
    /// (`...args: [A, B]`) as the parameters it stands for.
    pub(crate) fn signature(&mut self, signature: P<Signature>) -> TsSignature {
        let type_parameters = signature
            .type_parameters()
            .iter()
            .map(|&parameter| self.convert(parameter))
            .collect();
        let expanded = self
            .checker
            .get_expanded_parameters_exported(signature, true)
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        // A rest parameter left as it is declared, such as a union of tuples.
        let unexpanded = signature.has_rest_parameter()
            && expanded.len() == signature.parameters().len()
            && expanded.last().copied() == signature.parameters().last().copied();
        let parameters = expanded
            .into_iter()
            .map(|parameter| {
                let parameter_ty = self.checker.get_type_of_symbol_exported(parameter);
                TsParameter {
                    name: parameter.name().to_owned(),
                    ty: self.convert(parameter_ty),
                }
            })
            .collect();
        let return_ty = self
            .checker
            .get_return_type_of_signature_exported(signature);
        let min_argument_count = self.min_argument_count(signature, unexpanded);
        TsSignature {
            type_parameters,
            parameters,
            min_argument_count,
            has_rest: unexpanded
                || self
                    .checker
                    .has_effective_rest_parameter_exported(signature),
            return_type: self.convert(return_ty),
        }
    }

    /// How many arguments a call of `signature` must pass. A rest parameter
    /// instantiated as a tuple (`(...args: A) => R` with `A` the tuple `[x:
    /// number]`) requires the tuple's leading required elements, which the
    /// signature's own count, taken from its declaration, leaves out.
    fn min_argument_count(&mut self, signature: P<Signature>, unexpanded: bool) -> usize {
        let declared = signature.min_argument_count();
        if !signature.has_rest_parameter() || unexpanded {
            return declared;
        }
        let Some(&rest) = signature.parameters().last() else {
            return declared;
        };
        let leading = signature.parameters().len().saturating_sub(1);
        let rest_ty = self.checker.get_type_of_symbol_exported(rest);
        let rest_id = self.convert(rest_ty);
        match self.kind_of_converted(rest_id) {
            Some(TsTypeKind::Tuple { elements, .. }) => declared.max(
                leading.saturating_add(
                    elements
                        .iter()
                        .take_while(|element| element.kind == TsTupleElementKind::Required)
                        .count(),
                ),
            ),
            _ => declared,
        }
    }

    /// Index signatures of `ty`.
    fn index_signatures(&mut self, ty: P<Type>) -> Vec<TsIndexSignature> {
        let infos = self.checker.get_index_infos_of_type_exported(ty);
        infos
            .iter()
            .map(|info| TsIndexSignature {
                key: self.convert(info.key_type()),
                value: self.convert(info.value_type()),
                readonly: info.is_readonly(),
            })
            .collect()
    }

    /// Identity of a declared symbol.
    fn symbol_ref(&mut self, symbol: P<Symbol>) -> TsSymbolRef {
        TsSymbolRef {
            name: symbol.name().to_owned(),
            qualified_name: self.checker.get_fully_qualified_name_exported(symbol),
            declaration: symbol
                .declarations()
                .first()
                .and_then(|&node| location_of(node)),
        }
    }
}

/// The model kind of a string/number/boolean/bigint literal type, if `ty` is one.
fn literal_kind(ty: P<Type>) -> Option<TsTypeKind> {
    literal_kind_and_display(ty).map(|(kind, _)| kind)
}

/// A literal type's model kind together with its source spelling.
///
/// The spelling is used for literal slots Smelt creates itself (an enum
/// member's value), where the checker's `typeToString` would print the member
/// name (`Color.Green`) instead of the value.
fn literal_kind_and_display(ty: P<Type>) -> Option<(TsTypeKind, String)> {
    if !ty.flags().intersects(TypeFlags::Literal) {
        return None;
    }
    Some(match ty.as_literal_type().value()? {
        LiteralValue::String(text) => (
            TsTypeKind::StringLiteral(text.to_owned()),
            format!("{text:?}"),
        ),
        LiteralValue::Number(number) => (TsTypeKind::NumberLiteral(number.0), number.0.to_string()),
        LiteralValue::Boolean(value) => (TsTypeKind::BooleanLiteral(value), value.to_string()),
        LiteralValue::BigInt(value) => (
            TsTypeKind::BigIntLiteral(value.to_string()),
            format!("{value}n"),
        ),
    })
}

/// Maps tuple element flags to the model's arity role.
const fn element_kind(flags: ElementFlags) -> TsTupleElementKind {
    if flags.intersects(ElementFlags::Optional) {
        TsTupleElementKind::Optional
    } else if flags.intersects(ElementFlags::Rest) {
        TsTupleElementKind::Rest
    } else if flags.intersects(ElementFlags::Variadic) {
        TsTupleElementKind::Variadic
    } else {
        TsTupleElementKind::Required
    }
}

/// Source location of a declaration node, skipping leading trivia like oxc spans do.
pub(crate) fn location_of(node: P<ast::Node>) -> Option<TsLocation> {
    let file = ast::get_source_file_of_node(node)?;
    let pos = node.pos().source_offset()?;
    let end = node.end().source_offset()?;
    Some(TsLocation {
        file: file.file_name().to_owned(),
        start: tsrs_scanner::skip_trivia(file.text(), pos),
        end,
    })
}

/// A property name as the model spells it ([`TsProperty::name`]).
///
/// The checker names a symbol-keyed property with its internal prefix
/// (`\u{7f}@iterator@54` for `[Symbol.iterator]`); the model uses the
/// spelling TypeScript's own checker gives it (`__@iterator@54`), which no
/// source property can collide with being spelled by the user only as a quoted
/// key. Every other name is kept as written.
fn model_property_name(name: &str) -> String {
    match name.strip_prefix(ast::INTERNAL_SYMBOL_NAME_PREFIX) {
        Some(symbol) if symbol.starts_with('@') => format!("__{symbol}"),
        _ => name.to_owned(),
    }
}
