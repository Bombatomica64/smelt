use super::*;

/// The type parameter `name`.
fn param(types: &mut TypeInterner, name: u32) -> TypeId {
    types.intern(Type::TypeParam { name: Symbol(name) })
}

/// The signature that lists `own`, takes `params` and answers `return_ty`.
fn signature(own: &[u32], params: &[TypeId], return_ty: TypeId) -> Type {
    Type::Function(FunctionType {
        type_params: own.iter().map(|name| Symbol(*name)).collect(),
        ..FunctionType::new(params.to_vec(), return_ty)
    })
}

/// `<name>(value: name) => name`.
fn same(types: &mut TypeInterner, name: u32) -> TypeId {
    let own = param(types, name);
    types.intern(signature(&[name], &[own], own))
}

/// The function type `ty` is; one of nothing where it is another type.
fn function(types: &TypeInterner, ty: TypeId) -> FunctionType {
    if let Some(Type::Function(function)) = types.get(ty) {
        function.clone()
    } else {
        FunctionType::new(Vec::new(), TypeId(u32::MAX))
    }
}

#[test]
fn a_signature_is_one_type_however_its_parameters_are_named() {
    let mut types = TypeInterner::default();
    assert_eq!(same(&mut types, 1), same(&mut types, 2));
    let (own, other) = (param(&mut types, 1), param(&mut types, 2));
    let first = types.intern(signature(&[1, 2], &[own, other], own));
    // The order of the list says nothing, and neither does one nobody mentions.
    assert_eq!(
        first,
        types.intern(signature(&[2, 1, 3], &[other, own], other))
    );
    assert_ne!(
        first,
        types.intern(signature(&[1, 2], &[own, other], other))
    );
}

#[test]
fn a_parameter_of_the_program_is_not_one_of_the_signature() {
    let mut types = TypeInterner::default();
    let (own, outer) = (param(&mut types, 1), param(&mut types, 2));
    let listed = types.intern(signature(&[1], &[own, outer], own));
    let both = types.intern(signature(&[1, 2], &[own, outer], own));
    let none = types.intern(signature(&[], &[own, outer], own));
    assert_ne!(listed, both);
    assert_ne!(listed, none);
    let found = function(&types, listed);
    assert_eq!(found.type_params, [Symbol::own_param(0, 0)]);
    assert_eq!(found.params.get(1), Some(&outer));
}

#[test]
fn a_nested_signature_is_the_type_it_is_alone() {
    let mut types = TypeInterner::default();
    let alone = same(&mut types, 1);
    let outer = param(&mut types, 2);
    // `<T>(f: <U>(x: U) => U, x: T) => T`.
    let whole = types.intern(signature(&[2], &[alone, outer], outer));
    let found = function(&types, whole);
    assert_eq!(found.params.first(), Some(&alone));
    assert_eq!(found.type_params, [Symbol::own_param(1, 0)]);
}

#[test]
fn an_outer_parameter_inside_a_nested_signature_is_the_outer_ones() {
    let mut types = TypeInterner::default();
    let (outer, own) = (param(&mut types, 1), param(&mut types, 2));
    // `<T>(f: <U>(x: U, y: T) => U) => T`, spelled with either name first.
    let inner = types.intern(signature(&[2], &[own, outer], own));
    let whole = types.intern(signature(&[1], &[inner], outer));
    let swapped = types.intern(signature(&[1], &[outer, own], outer));
    assert_eq!(whole, types.intern(signature(&[2], &[swapped], own)));
}

#[test]
fn a_signature_put_in_for_a_parameter_keeps_its_own() {
    let mut types = TypeInterner::default();
    let given = same(&mut types, 1);
    let (own, outer) = (param(&mut types, 2), param(&mut types, 3));
    // `<V>(x: V, y: T) => V`, and the same with `<U>(x: U) => U` for `T`.
    let open = types.intern(signature(&[2], &[own, outer], own));
    let direct = types.intern(signature(&[2], &[own, given], own));
    let kind = types.get(open).cloned();
    let filled = kind.and_then(|open_type| {
        open_type.try_map_children(|part| Some(if part == outer { given } else { part }))
    });
    assert_eq!(filled.map(|found| types.intern(found)), Some(direct));
}

#[test]
fn a_look_up_finds_what_was_interned() {
    let mut types = TypeInterner::default();
    let id = same(&mut types, 1);
    let other = param(&mut types, 2);
    assert_eq!(types.lookup(&signature(&[2], &[other], other)), Some(id));
    let absent = signature(&[2], &[other, other], other);
    assert_eq!(types.lookup(&absent), None);
    let late = types.intern_late(absent);
    let named = param(&mut types, 1);
    assert_eq!(types.intern(signature(&[1], &[named, named], named)), late);
}

#[test]
fn an_opened_signature_has_what_is_given_for_its_own_parameters_alone() {
    let mut types = TypeInterner::default();
    let string = types.intern(Type::String);
    let inner = same(&mut types, 1);
    let own = param(&mut types, 1);
    // `<T>(f: <U>(x: U) => U, x: T) => T[]`.
    let list = types.intern(Type::List(own));
    let whole = types.intern(signature(&[1], &[inner, own], list));
    let found = function(&types, whole);
    let strings = types.intern(Type::List(string));
    let expected = FunctionType::new(vec![inner, string], strings);
    assert_eq!(types.opened(&found, &[string]), expected);
}

#[test]
fn a_stored_signature_and_its_body_name_a_parameter_alike() {
    let mut types = TypeInterner::default();
    let nested = same(&mut types, 1);
    let own = param(&mut types, 2);
    // `<T>(x: T) => [T, <U>(x: U) => U]`, whose body has a `T` of its own name.
    let pair = types.intern(Type::Tuple(vec![own, nested]));
    let mut written = FunctionType::new(vec![own], pair);
    written.type_params = vec![Symbol(2)];
    let names: HashMap<Symbol, Symbol> = types.own_names(&written).into_iter().collect();
    let whole = types.intern(Type::Function(written));
    let mut known = HashMap::new();
    let mut stored = |ty| types.stored_signature(ty, &names, &mut known);
    let (whole, pair, own) = (stored(whole), stored(pair), stored(own));
    assert_eq!(function(&types, whole), FunctionType::new(vec![own], pair));
    let parts: Vec<TypeId> = types
        .get(pair)
        .into_iter()
        .flat_map(Type::children)
        .collect();
    assert_eq!(parts.len(), 2);
    // The parameter of the signature inside is another one.
    let inner = parts.last().map(|part| function(&types, *part));
    assert_eq!(inner.as_ref().map(|found| found.params.len()), Some(1));
    assert_eq!(inner.as_ref().map(|found| found.type_params.len()), Some(0));
    assert_ne!(inner.map(|found| found.return_ty), Some(own));
}
