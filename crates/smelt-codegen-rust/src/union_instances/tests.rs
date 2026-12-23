//! Which enum stores the field of a generic declaration at type arguments.

use smelt_hir::{OriginalNameTable, SymbolInterner, TypeInterner};

use super::*;

const LEAF: Symbol = Symbol(10);
const NODE: Symbol = Symbol(11);
const T: Symbol = Symbol(0);
const U: Symbol = Symbol(1);

/// The union `Leaf<first> | Node<second>`.
fn leaf_or_node(types: &mut TypeInterner, first: TypeId, second: TypeId) -> TypeId {
    let leaf = types.intern(Type::Class {
        name: LEAF,
        args: vec![first],
    });
    let node = types.intern(Type::Class {
        name: NODE,
        args: vec![second],
    });
    types.intern(Type::Union(vec![leaf, node]))
}

/// The arguments with which `instance` is an instance of `generic`.
fn arguments(
    types: TypeInterner,
    generic: TypeId,
    instance: TypeId,
) -> Option<HashMap<Symbol, TypeId>> {
    let mir = Mir::new(
        types,
        SymbolInterner::default(),
        OriginalNameTable::default(),
    );
    let mut arguments = HashMap::new();
    binds(&mir, generic, instance, &mut arguments).then_some(arguments)
}

#[test]
fn an_instance_binds_every_parameter() {
    let mut types = TypeInterner::default();
    let param = types.intern(Type::TypeParam { name: T });
    let float = types.intern(Type::Float);
    let generic = leaf_or_node(&mut types, param, param);
    let instance = leaf_or_node(&mut types, float, float);

    assert_eq!(
        arguments(types, generic, instance),
        Some(HashMap::from([(T, float)]))
    );
}

#[test]
fn a_parameter_stands_for_one_type() {
    let mut types = TypeInterner::default();
    let param = types.intern(Type::TypeParam { name: T });
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let generic = leaf_or_node(&mut types, param, param);
    let mixed = leaf_or_node(&mut types, float, string);

    assert_eq!(arguments(types, generic, mixed), None);
}

#[test]
fn two_parameters_may_stand_for_two_types() {
    let mut types = TypeInterner::default();
    let first = types.intern(Type::TypeParam { name: T });
    let second = types.intern(Type::TypeParam { name: U });
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let generic = leaf_or_node(&mut types, first, second);
    let mixed = leaf_or_node(&mut types, float, string);

    assert_eq!(
        arguments(types, generic, mixed),
        Some(HashMap::from([(T, float), (U, string)]))
    );
}

#[test]
fn an_argument_may_hold_the_parameter_again() {
    // The next level of a non-regular alias: `E<T[]>` inside `E<T>`.
    let mut types = TypeInterner::default();
    let param = types.intern(Type::TypeParam { name: T });
    let list = types.intern(Type::List(param));
    let generic = leaf_or_node(&mut types, param, param);
    let deeper = leaf_or_node(&mut types, list, list);

    assert_eq!(
        arguments(types, generic, deeper),
        Some(HashMap::from([(T, list)]))
    );
}
