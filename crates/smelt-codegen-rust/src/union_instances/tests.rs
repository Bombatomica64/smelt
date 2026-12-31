//! Which enum stores the field of a generic declaration at type arguments.

use smelt_hir::{OriginalNameTable, SymbolInterner, TypeInterner};

use super::*;

const LEAF: Symbol = Symbol(10);
const NODE: Symbol = Symbol(11);
const SLOT: Symbol = Symbol(12);
const T: Symbol = Symbol(0);
const U: Symbol = Symbol(1);

/// What `mir` says of missing elements.
fn missing(mir: &Mir) -> MissingElements {
    MissingElements::of(mir, &smelt_mir::narrowing::AssertedOptionals::compute(mir))
}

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

/// A program with one interface `Slot<T> { held: <union> }`.
fn slot_program(types: TypeInterner, union: TypeId) -> Mir {
    let mut mir = Mir::new(
        types,
        SymbolInterner::default(),
        OriginalNameTable::default(),
    );
    mir.interfaces.push(smelt_mir::MirInterface {
        name: SLOT,
        type_params: vec![smelt_hir::TypeParamDef {
            name: T,
            constraint: None,
            default: None,
            span: smelt_hir::Span {
                file: smelt_hir::FileId(0),
                start: 0,
                end: 0,
            },
            implicit_param: None,
            callable_view: None,
        }],
        extends: Vec::new(),
        fields: vec![smelt_mir::MirField {
            name: Symbol(20),
            ty: union,
            visibility: smelt_hir::Visibility::Public,
            optional: false,
            span: smelt_hir::Span::new(smelt_hir::FileId(0), 0, 0),
        }],
        methods: Vec::new(),
        decode_facts: Vec::new(),
    });
    mir
}

/// The type `name<argument>`.
fn record_at(types: &mut TypeInterner, name: Symbol, argument: TypeId) -> TypeId {
    types.intern(Type::Class {
        name,
        args: vec![argument],
    })
}

#[test]
fn an_instance_lists_its_arms_in_the_order_of_the_enum() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let param = types.intern(Type::TypeParam { name: T });
    // The parameter stands after the text, a number before it.
    let generic = types.intern(Type::Union(vec![string, param]));
    let instance = types.intern(Type::Union(vec![float, string]));
    record_at(&mut types, SLOT, float);
    let mir = slot_program(types, generic);

    let found = FieldUnions::of(&mir, &|_| false, &missing(&mir)).instance(&mir, instance);

    assert_eq!(
        found.map(|enum_at| (enum_at.generic, enum_at.arms, enum_at.arguments)),
        Some((generic, vec![string, float], HashMap::from([(T, float)])))
    );
}

#[test]
fn a_bare_parameter_stands_for_a_record_too() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let param = types.intern(Type::TypeParam { name: T });
    let generic = types.intern(Type::Union(vec![string, param]));
    let boxed = record_at(&mut types, LEAF, float);
    let instance = types.intern(Type::Union(vec![string, boxed]));
    record_at(&mut types, SLOT, boxed);
    let mir = slot_program(types, generic);

    let found = FieldUnions::of(&mir, &|_| false, &missing(&mir)).instance(&mir, instance);

    assert_eq!(
        found.and_then(|enum_at| enum_at.argument(T)),
        Some(boxed),
        "`Leaf<number>` is the parameter, not another arm"
    );
}

#[test]
fn a_union_one_instance_dissolves_in_has_no_enum() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let param = types.intern(Type::TypeParam { name: T });
    let generic = types.intern(Type::Union(vec![string, param]));
    let instance = types.intern(Type::Union(vec![float, string]));
    record_at(&mut types, SLOT, float);
    // `T | string` at `string` is `string`.
    record_at(&mut types, SLOT, string);
    let mir = slot_program(types, generic);

    let unions = FieldUnions::of(&mir, &|_| false, &missing(&mir));

    assert_eq!(unions.instance(&mir, generic), None);
    assert_eq!(unions.instance(&mir, instance), None);
}

#[test]
fn a_union_with_an_enum_anyway_keeps_an_instance_two_could_hold() {
    let mut types = TypeInterner::default();
    let float = types.intern(Type::Float);
    let string = types.intern(Type::String);
    let param = types.intern(Type::TypeParam { name: T });
    let boxed = record_at(&mut types, SLOT, param);
    let float_box = record_at(&mut types, SLOT, float);
    // `Slot<number> | string` is the first at `number` and the second at `string`.
    let leaf_or_text = types.intern(Type::Union(vec![string, boxed]));
    let bare = types.intern(Type::Union(vec![param, float_box]));
    let instance = types.intern(Type::Union(vec![string, float_box]));
    types.intern(Type::Union(vec![float, float_box]));
    let mut mir = slot_program(types, leaf_or_text);
    let field = mir.interfaces.first().and_then(|slot| slot.fields.first());
    let second = field.cloned().map(|mut copy| {
        copy.ty = bare;
        copy
    });
    if let Some(slot) = mir.interfaces.first_mut() {
        slot.fields.extend(second);
    }

    let unions = FieldUnions::of(&mir, &|_| false, &missing(&mir));

    assert_eq!(
        unions.instance(&mir, instance).map(|found| found.generic),
        Some(leaf_or_text)
    );
    assert_eq!(
        unions.instance(&mir, bare).map(|found| found.generic),
        Some(bare)
    );
}
