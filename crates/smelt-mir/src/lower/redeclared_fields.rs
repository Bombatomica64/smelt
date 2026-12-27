//! Fields a subclass declares again at a narrower type.
//!
//! ```ts
//! class Animal { food: string | number = 1; }
//! class Dog extends Animal { declare food: string; }
//! ```
//!
//! An object has one property `food`, whichever class names it. The base's code
//! runs on a `Dog` too, and there it reads and writes a `string | number`. So the
//! property is stored where and as the first class of the chain declares it, and
//! `dog.food` is that storage read at the type `Dog` promises. That promise is an
//! assertion the program makes, as `animal.food as string` is. It is lowered as a
//! narrowing: a use that takes any `string | number` gets what is stored, also
//! where the base's code broke the promise.
//!
//! An abstract method is such a field, a stored callable: a subclass that declares
//! it again with a narrower answer (`abstract copy(): Leaf` over `copy(): Node`)
//! calls the stored one and asserts the answer.
//!
//! Only a type the stored value can be read at as it is counts as narrower
//! ([`Narrowing::reads_in_place`]). Any other pair of types keeps a field of the
//! subclass's own.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use smelt_hir::{
    Body, Class, Crate, ExprId, ExprKind, Item, Symbol, Type, TypeId, TypeInterner, Visibility,
    type_normalize::{peel_optional, rebuild_optional},
};

use crate::type_arguments::substitute_and_intern;

/// The type a class stores a field at that it declares narrower, in the scope of
/// the class's own type parameters, by class and field.
type StoredTypes = HashMap<(Symbol, Symbol), TypeId>;

/// The callables read at a narrower type, each with the read of the stored one and
/// that one's type.
type StoredCallables = HashMap<ExprId, (ExprId, TypeId)>;

/// `krate` with one field per property of an object: a field a class declares
/// again is dropped from it, and each use of it goes through the inherited one.
pub(super) fn share_redeclared_fields(krate: &Crate) -> Cow<'_, Crate> {
    let mut types = krate.types.clone();
    let stored = stored_types(krate, &mut types);
    if stored.is_empty() {
        return Cow::Borrowed(krate);
    }
    let mut shared = krate.clone();
    shared.types = types;
    for item in &mut shared.items {
        if let Item::Class(class) = item {
            let owner = class.name;
            class
                .fields
                .retain(|field| !stored.contains_key(&(owner, field.name)));
        }
    }
    let uses = Uses {
        classes: classes_by_name(krate),
        bounds: type_param_bounds(krate),
        stored,
    };
    for body in &mut shared.bodies {
        read_through_storage(body, &mut shared.types, &uses);
    }
    Cow::Owned(shared)
}

/// The classes of `krate` by name.
fn classes_by_name(krate: &Crate) -> HashMap<Symbol, &Class> {
    krate
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Class(class) => Some((class.name, &**class)),
            Item::Function(_)
            | Item::Interface(_)
            | Item::TypeAlias(_)
            | Item::Const(_)
            | Item::MutableGlobal(_) => None,
        })
        .collect()
}

/// The upper bound of each bounded type parameter of a function or a class.
fn type_param_bounds(krate: &Crate) -> HashMap<Symbol, TypeId> {
    krate
        .items
        .iter()
        .flat_map(|item| match item {
            Item::Function(function) => function.type_params.as_slice(),
            Item::Class(class) => class.type_params.as_slice(),
            Item::Interface(_) | Item::TypeAlias(_) | Item::Const(_) | Item::MutableGlobal(_) => {
                &[]
            }
        })
        .filter_map(|param| Some((param.name, param.constraint?)))
        .collect()
}

/// What `class` calls the type parameters of its base.
fn base_arguments(class: &Class, base: &Class) -> HashMap<Symbol, TypeId> {
    base.type_params
        .iter()
        .map(|param| param.name)
        .zip(class.base_args.iter().copied())
        .collect()
}

/// Every field some class declares narrower than the one it inherits, with the
/// type the first class of its chain that declares it stores.
fn stored_types(krate: &Crate, types: &mut TypeInterner) -> StoredTypes {
    let classes = classes_by_name(krate);
    let mut stored = StoredTypes::new();
    for class in classes.values() {
        // A frame of statics is no object of the base's: a static declared again
        // is another property.
        if class.statics_of.is_some() || !class.extra_bases.is_empty() {
            continue;
        }
        for field in &class.fields {
            // `#name` belongs to the class that spells it.
            if matches!(field.visibility, Visibility::Hidden) {
                continue;
            }
            let Some(first) = first_declared(&classes, types, class, field.name) else {
                continue;
            };
            let narrowing = Narrowing {
                classes: &classes,
                types,
            };
            if first != field.ty && narrowing.reads_in_place(first, field.ty) {
                stored.insert((class.name, field.name), first);
            }
        }
    }
    stored
}

/// The type the first ancestor of `class` that declares `field` gives it, in the
/// scope of `class`.
fn first_declared(
    classes: &HashMap<Symbol, &Class>,
    types: &mut TypeInterner,
    class: &Class,
    field: Symbol,
) -> Option<TypeId> {
    let mut found = None;
    let mut seen = HashSet::from([class.name]);
    // The arguments of the ancestors below the current one, nearest first.
    let mut arguments: Vec<HashMap<Symbol, TypeId>> = Vec::new();
    let mut current = class;
    while let Some(base) = current.base.and_then(|name| classes.get(&name).copied()) {
        if !seen.insert(base.name) || !base.extra_bases.is_empty() {
            break;
        }
        arguments.push(base_arguments(current, base));
        if let Some(declared) = base.fields.iter().find(|item| item.name == field) {
            found = Some((declared.ty, arguments.len()));
        }
        current = base;
    }
    let (declared, depth) = found?;
    Some(
        arguments
            .iter()
            .take(depth)
            .rev()
            .fold(declared, |ty, level| {
                substitute_and_intern(types, ty, level)
            }),
    )
}

/// Which types a stored value can be read at without another value being made.
struct Narrowing<'run> {
    /// The classes of the program.
    classes: &'run HashMap<Symbol, &'run Class>,
    /// The types of the program.
    types: &'run TypeInterner,
}

impl Narrowing<'_> {
    /// Whether a value stored at `held` that is a `wanted` is read as one in
    /// place: an optional as what it holds, a union as some of its arms, an object
    /// as one of a subclass, a callable as one with a narrower answer.
    ///
    /// Nothing is read out of an erased value here: a subclass that types what its
    /// base leaves `unknown` keeps a field that has a type.
    fn reads_in_place(&self, held: TypeId, wanted: TypeId) -> bool {
        let (held_base, held_undefined, held_null) = peel_optional(self.types, held);
        let (wanted_base, wanted_undefined, wanted_null) = peel_optional(self.types, wanted);
        if (wanted_undefined && !held_undefined) || (wanted_null && !held_null) {
            return false;
        }
        if held_base == wanted_base {
            return true;
        }
        match (self.types.get(held_base), self.types.get(wanted_base)) {
            (Some(Type::Union(arms)), Some(Type::Union(wanted_arms))) => {
                wanted_arms.iter().all(|arm| arms.contains(arm))
            }
            (Some(Type::Union(arms)), Some(_)) => arms.contains(&wanted_base),
            (Some(Type::Class { name: sup, .. }), Some(Type::Class { name: sub, .. })) => {
                self.derives_from(*sub, *sup)
            }
            (Some(Type::Function(stored)), Some(Type::Function(declared))) => {
                stored.params == declared.params
                    && stored.rest == declared.rest
                    && stored.is_async == declared.is_async
                    && (stored.return_ty == declared.return_ty
                        || self.reads_in_place(stored.return_ty, declared.return_ty))
            }
            _ => false,
        }
    }

    /// Whether the class `sub` extends `sup`, at any depth.
    fn derives_from(&self, sub: Symbol, sup: Symbol) -> bool {
        let mut seen = HashSet::from([sub]);
        let mut current = sub;
        while let Some(base) = self.classes.get(&current).and_then(|class| class.base) {
            if base == sup {
                return true;
            }
            if !seen.insert(base) {
                return false;
            }
            current = base;
        }
        false
    }
}

/// What decides which reads go through an inherited field.
struct Uses<'krate> {
    /// The classes of the program, as declared.
    classes: HashMap<Symbol, &'krate Class>,
    /// The bounds of the program's type parameters.
    bounds: HashMap<Symbol, TypeId>,
    /// The fields declared again.
    stored: StoredTypes,
}

impl Uses<'_> {
    /// The type the property `field` of a `receiver` is stored at, when the class
    /// that declares it for `receiver` declares it again.
    fn stored_type(
        &self,
        types: &mut TypeInterner,
        receiver: TypeId,
        field: Symbol,
    ) -> Option<TypeId> {
        let mut object = peel_optional(types, receiver).0;
        while let Some(Type::TypeParam { name }) = types.get(object) {
            object = peel_optional(types, *self.bounds.get(name)?).0;
        }
        let Some(Type::Class { name, args }) = types.get(object).cloned() else {
            return None;
        };
        let mut class = *self.classes.get(&name)?;
        let mut levels = vec![
            class
                .type_params
                .iter()
                .map(|param| param.name)
                .zip(args)
                .collect::<HashMap<_, _>>(),
        ];
        let mut seen = HashSet::from([name]);
        while !class.fields.iter().any(|item| item.name == field) {
            let base = *self.classes.get(&class.base?)?;
            if !seen.insert(base.name) {
                return None;
            }
            levels.push(base_arguments(class, base));
            class = base;
        }
        let stored = *self.stored.get(&(class.name, field))?;
        Some(
            levels
                .iter()
                .rev()
                .fold(stored, |ty, level| substitute_and_intern(types, ty, level)),
        )
    }
}

/// Makes every read of a field declared again a read of the stored one, asserted
/// at the type it had. A call of a stored callable asserts its answer.
fn read_through_storage(body: &mut Body, types: &mut TypeInterner, uses: &Uses<'_>) {
    let ids = || (0..).map(ExprId);
    let mut callables = StoredCallables::new();
    for id in ids().take(body.exprs.len()) {
        let Some(expr) = body.exprs.get(position(id)) else {
            continue;
        };
        let read_ty = expr.ty;
        let (receiver, field, optional) = if let ExprKind::Field { receiver, field } = expr.kind {
            (receiver, field, false)
        } else if let ExprKind::OptionalField { receiver, field } = expr.kind {
            (receiver, field, true)
        } else {
            continue;
        };
        let Some(declared) = body
            .exprs
            .get(position(receiver))
            .and_then(|object| uses.stored_type(types, object.ty, field))
        else {
            continue;
        };
        let stored = or_undefined(types, declared, optional);
        if stored == read_ty {
            continue;
        }
        let read = body.narrow_from(id, stored);
        if matches!(
            types.get(peel_optional(types, stored).0),
            Some(Type::Function(_))
        ) {
            callables.insert(id, (read, stored));
        }
    }
    if callables.is_empty() {
        return;
    }
    for id in ids().take(body.exprs.len()) {
        let Some(call) = body.exprs.get_mut(position(id)) else {
            continue;
        };
        let call_ty = call.ty;
        let ExprKind::ClosureCall { callee, .. } = &mut call.kind else {
            continue;
        };
        let Some((read, stored)) = callables.get(callee).copied() else {
            continue;
        };
        let (callable, undefined, _) = peel_optional(types, stored);
        let Some(Type::Function(function)) = types.get(callable) else {
            continue;
        };
        *callee = read;
        let answer = or_undefined(types, function.return_ty, undefined);
        if answer != call_ty {
            body.narrow_from(id, answer);
        }
    }
}

/// `ty`, or with `optional` what `?.` answers for it: `undefined` too.
fn or_undefined(types: &mut TypeInterner, ty: TypeId, optional: bool) -> TypeId {
    if !optional {
        return ty;
    }
    let (base, _, null) = peel_optional(types, ty);
    rebuild_optional(types, base, true, null)
}

/// Where the expression `id` is in its body.
fn position(id: ExprId) -> usize {
    usize::try_from(id.0).unwrap_or(usize::MAX)
}
