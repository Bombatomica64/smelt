//! Shared HIR type normalization helpers.
//!
//! Frontends can preserve source-language spelling while these helpers build
//! the canonical operational shapes that later MIR and Rust codegen expect.

use crate::{Absence, FunctionType, Type, TypeId, TypeInterner};

/// Options controlling how source-language type shapes are normalized.
#[derive(Debug, Clone, Copy)]
pub struct NormalizeOptions {
    /// Collapse nested optional wrappers into one optional wrapper.
    pub flatten_optional: bool,
    /// Collapse unions that only add `None` into `Optional<T>`.
    pub flatten_union_none: bool,
    /// Keep optional layers that may encode observable key/property presence.
    pub preserve_observable_absence: bool,
}

impl Default for NormalizeOptions {
    /// The default options: flatten optional layers and `None` unions, and do not preserve observable absence.
    fn default() -> Self {
        Self {
            flatten_optional: true,
            flatten_union_none: true,
            preserve_observable_absence: false,
        }
    }
}

/// Intern an optional type after applying canonical optional flattening.
///
/// The absent value is JavaScript's `undefined` (Python's `None`); see
/// [`optional_with`] for a `null`.
pub fn optional_of(types: &mut TypeInterner, inner: TypeId) -> TypeId {
    optional_with(types, inner, Absence::Undefined)
}

/// Intern `inner` or `absence`, in canonical form.
///
/// An optional layer of the same absence is absorbed (`(T | null) | null` is
/// `T | null`). Layers of both absences nest in one fixed order, `undefined`
/// outside: `Optional(Optional(T, Null), Undefined)`, a Rust
/// `Option<Option<T>>` whose outer `None` is `undefined` and whose
/// `Some(None)` is `null`. So `T | null | undefined` has one spelling
/// whichever way it was assembled, which is what makes a generic `V | null`
/// at `V = number | undefined` the same type as the source's
/// `number | null | undefined`.
pub fn optional_with(types: &mut TypeInterner, inner: TypeId, absence: Absence) -> TypeId {
    // A Python value of no static type can already be `None`.
    if matches!(types.get(inner), Some(Type::PyValue)) {
        return inner;
    }
    let normalized_inner = normalize_type(types, inner, NormalizeOptions::default());
    if let Some(declinable) = declined_outside(types, normalized_inner, absence) {
        return declinable;
    }
    let (base, undefined, null) = peel_optional(types, normalized_inner);
    let undefined = undefined || absence == Absence::Undefined;
    let null = null || absence == Absence::Null;
    rebuild_optional(types, base, undefined, null)
}

/// `inner` or `absence` when one of the two is `NotImplemented`: its layer is one,
/// outside every other. `inner` is normalized.
fn declined_outside(types: &mut TypeInterner, inner: TypeId, absence: Absence) -> Option<TypeId> {
    let answer = match (types.get(inner), absence) {
        (Some(&Type::Optional(answer, Absence::Declined)), Absence::Declined) => answer,
        (Some(&Type::Optional(answer, Absence::Declined)), other) => {
            optional_with(types, answer, other)
        }
        (Some(&Type::DECLINED), Absence::Declined) => return Some(inner),
        (_, Absence::Declined) => inner,
        _ => return None,
    };
    Some(types.intern(Type::Optional(answer, Absence::Declined)))
}

/// Wrap `inner` in one optional layer of `absence`, keeping mixed layers in
/// canonical order.
///
/// Unlike [`optional_with`], a layer of the same absence is not absorbed: a
/// substitution that rebuilds `Optional(V, a)` keeps exactly the layers it
/// had. Only a `null` layer around an `undefined` one moves inside it, so
/// `V | null` at `V = T | undefined` is the canonical
/// `Optional(Optional(T, Null), Undefined)`.
pub fn wrap_optional(types: &mut TypeInterner, inner: TypeId, absence: Absence) -> TypeId {
    if absence == Absence::Null
        && let Some(Type::Optional(nested, Absence::Undefined)) = types.get(inner).cloned()
    {
        let moved = wrap_optional(types, nested, Absence::Null);
        return types.intern(Type::Optional(moved, Absence::Undefined));
    }
    types.intern(Type::Optional(inner, absence))
}

/// `ty` widened to admit `undefined`, as an optional slot (`x?: T`) is.
///
/// A type that admits it already is returned as it is; a `T | null` gains
/// the outer `undefined` layer (`Optional(Optional(T, Null), Undefined)`).
pub fn admit_undefined(types: &mut TypeInterner, ty: TypeId) -> TypeId {
    let (_, undefined, _) = peel_optional(types, ty);
    if undefined {
        ty
    } else {
        wrap_optional(types, ty, Absence::Undefined)
    }
}

/// Split `ty` into the first type that is not `undefined` or `null` too and the absences of the
/// optional layers around it: `(base, admits undefined, admits null)`.
#[must_use]
pub fn peel_optional(types: &TypeInterner, ty: TypeId) -> (TypeId, bool, bool) {
    let mut base = ty;
    let (mut undefined, mut null) = (false, false);
    while let Some(Type::Optional(inner, absence)) = types.get(base) {
        match absence {
            Absence::Undefined => undefined = true,
            Absence::Null => null = true,
            // `NotImplemented` is an answer, not the absence of one.
            Absence::Declined => break,
        }
        base = *inner;
    }
    (base, undefined, null)
}

/// Whether one look at a value says whether it is a `ty`: a primitive, a union of
/// them, or one that may be absent.
#[must_use]
pub fn is_checked_at_once(types: &TypeInterner, ty: TypeId) -> bool {
    match types.get(peel_optional(types, ty).0) {
        Some(Type::Float | Type::String | Type::Bool | Type::BigInt) => true,
        Some(Type::Union(members)) => members.iter().all(|own| is_checked_at_once(types, *own)),
        _ => false,
    }
}

/// Wrap `base` in the canonical optional layers for the given absences (see
/// [`optional_with`]); `base` itself when it admits neither.
///
/// A bare `undefined` base that also admits `null` is `null | undefined`,
/// whose one spelling is the optional `null` (`Optional(Null, Undefined)`),
/// as a union of the two normalizes; a bare `null` base needs no `null`
/// layer of its own.
pub fn rebuild_optional(
    types: &mut TypeInterner,
    base: TypeId,
    undefined: bool,
    null: bool,
) -> TypeId {
    let null = null && !matches!(types.get(base), Some(Type::None(Absence::Null)));
    if null && matches!(types.get(base), Some(Type::None(Absence::Undefined))) {
        let null_ty = types.intern(Type::NULL);
        return types.intern(Type::Optional(null_ty, Absence::Undefined));
    }
    let mut ty = base;
    if null {
        ty = types.intern(Type::Optional(ty, Absence::Null));
    }
    if undefined {
        ty = types.intern(Type::Optional(ty, Absence::Undefined));
    }
    ty
}

/// Return the non-nullish part of an optional or `None`-containing union.
pub fn non_nullish_type(types: &mut TypeInterner, ty: TypeId) -> Option<TypeId> {
    match types.get(ty).cloned() {
        Some(Type::Optional(..)) => {
            let (base, _, _) = peel_optional(types, ty);
            Some(normalize_type(types, base, NormalizeOptions::default()))
        }
        Some(Type::Union(items)) => {
            let mut remaining = Vec::new();
            for item in items {
                if types.get(item).is_some_and(Type::is_bare_absent) {
                    continue;
                }
                let normalized = normalize_type(types, item, NormalizeOptions::default());
                let (flattened, _, _) = peel_optional(types, normalized);
                if !remaining.contains(&flattened) {
                    remaining.push(flattened);
                }
            }
            match remaining.as_slice() {
                [] => None,
                [single] => Some(*single),
                _ => Some(types.intern(Type::Union(remaining))),
            }
        }
        Some(Type::None(_)) | None => None,
        Some(_) => Some(normalize_type(types, ty, NormalizeOptions::default())),
    }
}

/// Normalize a type into the canonical operational shape used downstream.
pub fn normalize_type(types: &mut TypeInterner, ty: TypeId, options: NormalizeOptions) -> TypeId {
    let Some(original) = types.get(ty).cloned() else {
        return ty;
    };
    match original {
        Type::List(item) => {
            let item = normalize_type(types, item, options);
            types.intern(Type::List(item))
        }
        Type::Set(item) => {
            let item = normalize_type(types, item, options);
            types.intern(Type::Set(item))
        }
        Type::Dict(key, value) => {
            let key = normalize_type(types, key, options);
            let value = normalize_type(types, value, options);
            types.intern(Type::Dict(key, value))
        }
        Type::JsMap(key, value) => {
            let key = normalize_type(types, key, options);
            let value = normalize_type(types, value, options);
            types.intern(Type::JsMap(key, value))
        }
        Type::Tuple(items) => {
            let items = items
                .into_iter()
                .map(|item| normalize_type(types, item, options))
                .collect();
            types.intern(Type::Tuple(items))
        }
        Type::Optional(inner, absence) => normalize_optional_type(types, inner, absence, options),
        Type::Union(items) => normalize_union_type(types, items, options),
        Type::Class { name, args } => {
            let args = args
                .into_iter()
                .map(|arg| normalize_type(types, arg, options))
                .collect();
            types.intern(Type::Class { name, args })
        }
        Type::Function(function) => {
            let params = function
                .params
                .into_iter()
                .map(|param| normalize_type(types, param, options))
                .collect();
            let return_ty = normalize_type(types, function.return_ty, options);
            types.intern(Type::Function(FunctionType {
                params,
                rest: function.rest,
                required_params: function.required_params,
                mutable_params: function.mutable_params,
                return_ty,
                is_async: function.is_async,
                may_throw: function.may_throw,
            }))
        }
        Type::Mapped(base) => {
            let base = normalize_type(types, base, options);
            types.intern(Type::Mapped(base))
        }
        Type::Future(item) => {
            let item = normalize_type(types, item, options);
            types.intern(Type::Future(item))
        }
        Type::Generator {
            is_async,
            yield_ty,
            return_ty,
            next_ty,
        } => {
            let yield_ty = normalize_type(types, yield_ty, options);
            let return_ty = normalize_type(types, return_ty, options);
            let next_ty = normalize_type(types, next_ty, options);
            types.intern(Type::Generator {
                is_async,
                yield_ty,
                return_ty,
                next_ty,
            })
        }
        Type::GeneratorResult {
            yield_ty,
            return_ty,
        } => {
            let yield_ty = normalize_type(types, yield_ty, options);
            let return_ty = normalize_type(types, return_ty, options);
            types.intern(Type::GeneratorResult {
                yield_ty,
                return_ty,
            })
        }
        // Not evaluated here: only a call that binds the object can do that.
        Type::IndexedAccess { object, index } => {
            let object = normalize_type(types, object, options);
            let index = normalize_type(types, index, options);
            types.intern(Type::IndexedAccess { object, index })
        }
        Type::Bool
        | Type::Int
        | Type::PyInt
        | Type::FixedInt(_)
        | Type::BigInt
        | Type::Float
        | Type::String
        | Type::PyStr
        | Type::Symbol
        | Type::PropKey
        | Type::Unknown
        | Type::PyValue
        | Type::Never
        | Type::TypeParam { .. }
        | Type::None(_) => ty,
    }
}

/// Whether the union `ty` has a bare `absent` arm that needs a layer of its own.
///
/// An erased arm makes the whole union the erased value, which holds each absence
/// itself.
fn union_holds_bare(types: &TypeInterner, ty: TypeId, absent: Absence) -> bool {
    let Some(Type::Union(arms)) = types.get(ty) else {
        return false;
    };
    let has = |wanted: &Type| arms.iter().any(|arm| types.get(*arm) == Some(wanted));
    has(&Type::None(absent)) && !has(&Type::Unknown)
}

/// Normalize an optional wrapper while preserving one operational `Option`.
fn normalize_optional_type(
    types: &mut TypeInterner,
    inner: TypeId,
    absence: Absence,
    options: NormalizeOptions,
) -> TypeId {
    if matches!(types.get(inner), Some(Type::PyValue)) {
        return inner;
    }
    let normalized_inner = normalize_type(types, inner, options);
    if let Some(declinable) = declined_outside(types, normalized_inner, absence) {
        return declinable;
    }
    if options.flatten_optional
        && !options.preserve_observable_absence
        && matches!(types.get(normalized_inner), Some(Type::Optional(..)))
    {
        let (base, undefined, null) = peel_optional(types, normalized_inner);
        return rebuild_optional(
            types,
            base,
            undefined || absence == Absence::Undefined,
            null || absence == Absence::Null,
        );
    }
    if options.flatten_union_none
        && !options.preserve_observable_absence
        && let Some(Type::Union(items)) = types.get(normalized_inner).cloned()
    {
        let union_ty = types.intern(Type::Union(items));
        let Some(non_nullish) = non_nullish_type(types, union_ty) else {
            return types.intern(Type::Optional(normalized_inner, absence));
        };
        // The absent arms `non_nullish` left out are layers of the optional.
        let mut optional = optional_with(types, non_nullish, absence);
        for absent in [Absence::Null, Absence::Undefined] {
            if union_holds_bare(types, normalized_inner, absent) {
                optional = optional_with(types, optional, absent);
            }
        }
        return optional;
    }
    types.intern(Type::Optional(normalized_inner, absence))
}

/// The union of `items` when one of them is `NotImplemented` or may be it: the union
/// of what the rest answer, or that.
fn declinable_union(
    types: &mut TypeInterner,
    items: &[TypeId],
    options: NormalizeOptions,
) -> Option<TypeId> {
    let is_declined = |ty: TypeId| {
        matches!(
            types.get(ty),
            Some(Type::None(Absence::Declined) | Type::Optional(_, Absence::Declined))
        )
    };
    if !items.iter().any(|item| is_declined(*item)) {
        return None;
    }
    let answers = items.iter().filter_map(|item| match types.get(*item) {
        Some(Type::None(Absence::Declined)) => None,
        Some(&Type::Optional(answer, Absence::Declined)) => Some(answer),
        _ => Some(*item),
    });
    let answers = answers.collect::<Vec<_>>();
    if answers.is_empty() {
        return Some(types.intern(Type::DECLINED));
    }
    let answer = normalize_union_type(types, answers, options);
    Some(optional_with(types, answer, Absence::Declined))
}

/// Normalize unions, including `T | None` into canonical optional values.
fn normalize_union_type(
    types: &mut TypeInterner,
    items: Vec<TypeId>,
    options: NormalizeOptions,
) -> TypeId {
    // A union with a member of no static type has none either.
    if let Some(dynamic) = items
        .iter()
        .find(|item| matches!(types.get(**item), Some(Type::PyValue)))
    {
        return *dynamic;
    }
    if let Some(declinable) = declinable_union(types, &items, options) {
        return declinable;
    }
    let none_ty = types.intern(Type::UNDEFINED);
    let mut normalized = Vec::new();
    let mut has_none = false;
    let mut has_null = false;
    // Whether a `null` came from an optional layer (`Optional(_, Null)`)
    // rather than from a bare `null` arm.
    let mut null_layer = false;
    for item in items {
        let item = normalize_type(types, item, options);
        match types.get(item) {
            Some(Type::None(Absence::Undefined)) => {
                has_none = true;
                continue;
            }
            Some(Type::None(Absence::Null)) => {
                has_null = true;
                continue;
            }
            _ => {}
        }
        let item = if matches!(types.get(item), Some(Type::Optional(..)))
            && options.flatten_union_none
            && !options.preserve_observable_absence
        {
            let (base, undefined, null) = peel_optional(types, item);
            has_none |= undefined;
            has_null |= null;
            null_layer |= null;
            base
        } else {
            item
        };
        // A union is never an arm of a union: `PropertyKey | PropertyKey[]`
        // composes the alias's own union with a list, and codegen reads only a
        // union's top-level arms (its tagged enum, `typeof` routing, arm
        // projection). The nested arms are already normalized.
        let arms = match types.get(item) {
            Some(Type::Union(nested)) => nested.clone(),
            _ => vec![item],
        };
        for arm in arms {
            match types.get(arm) {
                Some(Type::None(Absence::Undefined)) => has_none = true,
                Some(Type::None(Absence::Null)) => has_null = true,
                _ if !normalized.contains(&arm) => normalized.push(arm),
                _ => {}
            }
        }
    }
    // A bare absent arm is its own absent value: `undefined` (Python's
    // `None`) or `null`.
    match (
        normalized.as_slice(),
        (has_none || has_null) && options.flatten_union_none,
    ) {
        // Only absent values: `null | undefined` is the optional `null`
        // (`Some(JsNull)` is `null`, `None` is `undefined`).
        ([], _) if has_null && has_none => {
            let null = types.intern(Type::NULL);
            types.intern(Type::Optional(null, Absence::Undefined))
        }
        ([], _) if has_null => types.intern(Type::NULL),
        ([], _) => none_ty,
        ([single], true) => rebuild_optional(types, *single, has_none, has_null),
        ([single], false) => *single,
        // Two or more present arms. A `null` that an optional layer carried
        // stays a layer around the present union. A bare absent arm stays an
        // arm, as a bare `undefined` arm always has: the annotation lowering
        // keeps such a union as written when an arm is stored erased
        // (`union_arm_has_concrete_storage`), and normalizing must not undo
        // that choice. A union with an erased arm is the erased value, which
        // holds both absent values itself (`SmeltUnknown::Null`/`Undefined`),
        // so a layer's `null` becomes an arm there too. The absent arms come
        // last, `null` before `undefined`, so the same union has one id.
        (_, true) if !options.preserve_observable_absence => {
            let erased = normalized
                .iter()
                .any(|arm| matches!(types.get(*arm), Some(Type::Unknown)));
            if null_layer && !erased {
                let union = types.intern(Type::Union(normalized));
                return rebuild_optional(types, union, has_none, true);
            }
            if has_null {
                normalized.push(types.intern(Type::NULL));
            }
            if has_none || !has_null {
                normalized.push(none_ty);
            }
            types.intern(Type::Union(normalized))
        }
        _ => types.intern(Type::Union(normalized)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flattens_nested_optional_types() {
        let mut types = TypeInterner::default();
        let float = types.intern(Type::Float);
        let optional = types.intern(Type::Optional(float, Absence::Undefined));
        let nested = types.intern(Type::Optional(optional, Absence::Undefined));

        let normalized = normalize_type(&mut types, nested, NormalizeOptions::default());

        assert_eq!(
            types.get(normalized),
            Some(&Type::Optional(float, Absence::Undefined))
        );
    }

    #[test]
    fn flattens_union_none_into_optional() {
        let mut types = TypeInterner::default();
        let string = types.intern(Type::String);
        let none = types.intern(Type::UNDEFINED);
        let union = types.intern(Type::Union(vec![string, none]));

        let normalized = normalize_type(&mut types, union, NormalizeOptions::default());

        assert_eq!(
            types.get(normalized),
            Some(&Type::Optional(string, Absence::Undefined))
        );
    }

    /// `T | number | null` at `T = string | undefined`.
    #[test]
    fn a_null_layer_keeps_the_undefined_of_an_arm() {
        let mut types = TypeInterner::default();
        let float = types.intern(Type::Float);
        let string = types.intern(Type::String);
        let absent_string = types.intern(Type::Optional(string, Absence::Undefined));
        let union = types.intern(Type::Union(vec![absent_string, float]));
        let nullable = types.intern(Type::Optional(union, Absence::Null));

        let normalized = normalize_type(&mut types, nullable, NormalizeOptions::default());

        let (present, undefined, null) = peel_optional(&types, normalized);
        let union = types.intern(Type::Union(vec![string, float]));
        let expected = normalize_type(&mut types, union, NormalizeOptions::default());
        assert_eq!(present, expected);
        assert!(undefined && null);
    }

    #[test]
    fn not_implemented_is_outside_every_other_absence() {
        let mut types = TypeInterner::default();
        let string = types.intern(Type::String);
        let none = types.intern(Type::UNDEFINED);
        let declined = types.intern(Type::DECLINED);
        let optional = types.intern(Type::Optional(string, Absence::Undefined));
        let expected = types.intern(Type::Optional(optional, Absence::Declined));

        let declinable = types.intern(Type::Optional(string, Absence::Declined));
        for members in [
            vec![string, none, declined],
            vec![declined, optional],
            vec![none, declinable],
        ] {
            let union = types.intern(Type::Union(members));
            let normalized = normalize_type(&mut types, union, NormalizeOptions::default());
            assert_eq!(normalized, expected);
        }
        assert_eq!(optional_of(&mut types, declinable), expected);
        let again = optional_with(&mut types, expected, Absence::Declined);
        assert_eq!(again, expected);
        // It is no `null`: a function of TypeScript that answers one has another type.
        let nullable = optional_with(&mut types, string, Absence::Null);
        assert_ne!(nullable, declinable);
    }

    #[test]
    fn normalizes_contained_function_types() {
        let mut types = TypeInterner::default();
        let float = types.intern(Type::Float);
        let string = types.intern(Type::String);
        let optional_float = types.intern(Type::Optional(float, Absence::Undefined));
        let nested_param = types.intern(Type::Optional(optional_float, Absence::Undefined));
        let optional_string = types.intern(Type::Optional(string, Absence::Undefined));
        let nested_return = types.intern(Type::Optional(optional_string, Absence::Undefined));
        let function = types.intern(Type::Function(FunctionType {
            params: vec![nested_param],
            rest: None,
            required_params: None,
            mutable_params: Vec::new(),
            return_ty: nested_return,
            is_async: false,
            may_throw: false,
        }));

        let normalized = normalize_type(&mut types, function, NormalizeOptions::default());

        let Some(Type::Function(function)) = types.get(normalized) else {
            panic!("expected normalized function type");
        };
        assert_eq!(
            types.get(function.params[0]),
            Some(&Type::Optional(float, Absence::Undefined))
        );
        assert_eq!(
            types.get(function.return_ty),
            Some(&Type::Optional(string, Absence::Undefined))
        );
    }
}
