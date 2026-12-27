//! What is one instance, what is another, and that asking always ends.

#![expect(
    clippy::expect_used,
    reason = "a test fails fast on an instance that is not there"
)]

use super::{
    Binder, CallSignature, Declaration, InstanceKey, Instances, MadeOf, Outcome, Unresolved,
};
use crate::{ItemId, Symbol, Type, TypeId, TypeInterner};

/// The type parameters of the tests' declarations.
const T: Symbol = Symbol(1);
/// The second one.
const U: Symbol = Symbol(2);

/// A signature with every argument required.
fn signature(params: &[TypeId], return_ty: TypeId) -> CallSignature {
    CallSignature {
        params: params.to_vec(),
        rest: None,
        required_params: Some(params.len()),
        return_ty,
    }
}

/// The key of the item `item`, whose body reads each of `names`.
fn key(
    types: &TypeInterner,
    item: u32,
    names: &[Symbol],
    declared: &CallSignature,
    binding: &[(Symbol, TypeId)],
    asked: &CallSignature,
) -> InstanceKey {
    let binders: Vec<Binder> = names
        .iter()
        .map(|name| Binder {
            name: *name,
            is_read: true,
        })
        .collect();
    let declaration = Declaration {
        item: ItemId(item),
        binders,
        signature: declared.clone(),
    };
    InstanceKey::new(types, &declaration, binding, Some(asked))
}

/// No record of these tests is one the compiler made.
const fn no_shape(_: Symbol) -> Option<Vec<(Symbol, TypeId)>> {
    None
}

#[test]
fn a_signature_the_binding_gives_makes_no_other_instance() {
    let mut types = TypeInterner::default();
    let number = types.intern(Type::Float);
    let text = types.intern(Type::String);
    let of_t = types.intern(Type::TypeParam { name: T });
    let list_of_t = types.intern(Type::List(of_t));
    let numbers = types.intern(Type::List(number));
    let declared = signature(&[list_of_t], of_t);
    let binding = [(T, number)];
    let written = key(
        &types,
        0,
        &[T],
        &declared,
        &binding,
        &signature(&[numbers], number),
    );
    let mut instances = Instances::default();
    let first = instances.request((&types, &no_shape), written.clone(), None);
    let again = instances.request((&types, &no_shape), written.clone(), None);
    assert_eq!(first, again, "one request asked twice");
    assert_eq!(written.asked, None, "`number` is what `T` gives");
    // A result only the use knows is another function.
    let wider = key(
        &types,
        0,
        &[T],
        &declared,
        &binding,
        &signature(&[numbers], text),
    );
    assert_ne!(written, wider);
    // And so is one that packs its arguments.
    let packed = CallSignature {
        rest: Some(0),
        ..signature(&[numbers], number)
    };
    assert_ne!(written, key(&types, 0, &[T], &declared, &binding, &packed));
}

/// Keys that a map by name, by the types of the signature, or by the bound
/// types without their parameters would take for one.
#[test]
fn what_only_looks_equal_is_another_instance() {
    let mut types = TypeInterner::default();
    let number = types.intern(Type::Float);
    let text = types.intern(Type::String);
    let of_t = types.intern(Type::TypeParam { name: T });
    let of_u = types.intern(Type::TypeParam { name: U });
    let either = types.intern(Type::Union(vec![of_t, of_u]));
    let bound = types.intern(Type::Union(vec![number, text]));
    let declared = signature(&[either], number);
    let asked = signature(&[bound], number);
    let one = key(
        &types,
        0,
        &[T, U],
        &declared,
        &[(T, number), (U, text)],
        &asked,
    );
    // The same parameter and result types, and a body that reads `T` another way.
    let swapped = key(
        &types,
        0,
        &[T, U],
        &declared,
        &[(T, text), (U, number)],
        &asked,
    );
    assert_ne!(one, swapped, "the binding tells them apart");
    // Another declaration, whatever its name is.
    let other = key(
        &types,
        1,
        &[T, U],
        &declared,
        &[(T, number), (U, text)],
        &asked,
    );
    assert_ne!(one, other, "the declaration tells them apart");
    // The order the bindings come in does not.
    let reordered = key(
        &types,
        0,
        &[T, U],
        &declared,
        &[(U, text), (T, number)],
        &asked,
    );
    assert_eq!(one, reordered);
}

#[test]
fn a_parameter_nothing_names_makes_no_other_instance() {
    let mut types = TypeInterner::default();
    let number = types.intern(Type::Float);
    let text = types.intern(Type::String);
    let plain = signature(&[number], number);
    let at = |is_read: bool, bound: TypeId| {
        let declaration = Declaration {
            item: ItemId(0),
            binders: vec![Binder { name: T, is_read }],
            signature: plain.clone(),
        };
        InstanceKey::new(&types, &declaration, &[(T, bound)], Some(&plain))
    };
    assert_eq!(at(false, number), at(false, text));
    assert_ne!(at(true, number), at(true, text));
}

#[test]
fn a_type_an_argument_mentioned_first_is_the_spelled_one() {
    let mut types = TypeInterner::default();
    let _ = types.set_mentioning(true);
    let mentioned = types.intern(Type::Set(TypeId(0)));
    let _ = types.set_mentioning(false);
    let spelled = types.intern(Type::Set(TypeId(0)));
    assert_ne!(mentioned, spelled, "two ids of one type");
    let of_t = types.intern(Type::TypeParam { name: T });
    let declared = signature(&[of_t], of_t);
    let at = |ty| {
        key(
            &types,
            0,
            &[T],
            &declared,
            &[(T, ty)],
            &signature(&[ty], ty),
        )
    };
    assert_eq!(at(mentioned), at(spelled));
}

/// Each body asks for its own declaration at the type `grow` makes of its own.
fn chain(
    types: &mut TypeInterner,
    start: TypeId,
    mut grow: impl FnMut(&mut TypeInterner, TypeId) -> TypeId,
) -> (usize, Option<Outcome>) {
    let of_t = types.intern(Type::TypeParam { name: T });
    let declared = signature(&[of_t], of_t);
    let mut instances = Instances::default();
    let (mut at, mut asker, mut asked) = (start, None, 0);
    loop {
        let wanted = key(types, 0, &[T], &declared, &[(T, at)], &signature(&[at], at));
        let id = instances.request((types, &no_shape), wanted, asker);
        if instances.outcome(id) != Some(Outcome::Pending) || asker == Some(id) || asked == 50 {
            return (asked, instances.outcome(id));
        }
        (at, asker, asked) = (grow(types, at), Some(id), asked + 1);
    }
}

#[test]
fn a_chain_of_ever_larger_types_is_cut_at_the_first_that_grows() {
    let mut types = TypeInterner::default();
    let number = types.intern(Type::Float);
    let text = types.intern(Type::String);
    let expanding = Some(Outcome::Unresolved(Unresolved::ExpandingRecursion));
    let listed = chain(&mut types, number, |types, ty| types.intern(Type::List(ty)));
    assert_eq!(listed, (1, expanding));
    // A tuple one longer each time never has the same number of parts.
    let first = types.intern(Type::Tuple(vec![number]));
    let longer = chain(&mut types, first, |types, ty| {
        let mut items: Vec<_> = types.get(ty).expect("a tuple").children().collect();
        items.push(text);
        types.intern(Type::Tuple(items))
    });
    assert_eq!(longer, (1, expanding));
    // A body that calls itself as it is asks for itself, and that is all.
    assert_eq!(
        chain(&mut types, number, |_, ty| ty),
        (1, Some(Outcome::Pending))
    );
}

/// Two records that hold lists of themselves are alike all the way round, and a
/// record that holds none is below neither. A walk that forgot where it had
/// been would never come back from either question.
#[test]
fn records_that_hold_themselves_are_compared_once() {
    let mut types = TypeInterner::default();
    let number = types.intern(Type::Float);
    let text = types.intern(Type::String);
    let (value, kids) = (Symbol(10), Symbol(11));
    let mut tree = |name: Symbol, held: TypeId| {
        let own = types.intern(Type::Class {
            name,
            args: Vec::new(),
        });
        let list = types.intern(Type::List(own));
        (own, name, vec![(value, held), (kids, list)])
    };
    let of_numbers = tree(Symbol(20), number);
    let of_texts = tree(Symbol(21), text);
    let of_trees = tree(Symbol(22), of_numbers.0);
    let more_numbers = tree(Symbol(23), number);
    let records = [&of_numbers, &of_texts, &of_trees, &more_numbers];
    let shape = |name: Symbol| {
        let record = records.iter().find(|record| record.1 == name)?;
        Some(record.2.clone())
    };
    let made_of = MadeOf {
        types: &types,
        shape: &shape,
    };
    assert!(made_of.embeds(of_numbers.0, of_trees.0));
    assert!(made_of.embeds(of_numbers.0, more_numbers.0));
    assert!(!made_of.embeds(of_numbers.0, of_texts.0));
    assert!(!made_of.embeds(of_trees.0, of_numbers.0));
}

/// The type a case of `proofs/cases/requests.json` writes.
fn written_type(types: &mut TypeInterner, written: &serde_json::Value) -> TypeId {
    let parts: &[serde_json::Value] = written.as_array().map_or(&[], Vec::as_slice);
    let made_by = parts.first().unwrap_or(written).as_str();
    let held: Vec<TypeId> = parts
        .iter()
        .skip(1)
        .map(|part| written_type(types, part))
        .collect();
    let only = held.first().copied();
    let ty = match (made_by.expect("a type has a name"), only) {
        ("number", None) => Type::Float,
        ("text", None) => Type::String,
        ("list", Some(item)) => Type::List(item),
        ("set", Some(item)) => Type::Set(item),
        ("tuple", _) => Type::Tuple(held),
        (other, _) => panic!("unknown type `{other}`"),
    };
    types.intern(ty)
}

/// The shared cases of `proofs/cases/requests.json`, which `AnTT` runs on the
/// model that `asking_ends` is about.
#[test]
fn requests_are_taken_as_the_shared_cases_say() {
    let text = include_str!("../../../../proofs/cases/requests.json");
    let file: serde_json::Value = serde_json::from_str(text).expect("the cases are JSON");
    let cases = file.get("cases").and_then(serde_json::Value::as_array);
    for case in cases.expect("a list of cases") {
        let asks = case.get("asks").and_then(serde_json::Value::as_array);
        let mut asks = asks.expect("a list of types").iter();
        let first = asks.next().expect("a first request");
        let mut types = TypeInterner::default();
        let start = written_type(&mut types, first);
        let (asked, last) = chain(&mut types, start, |types, ty| {
            asks.next().map_or(ty, |next| written_type(types, next))
        });
        // A chain that runs out of types asks for its last once more.
        let taken = case.get("taken").and_then(serde_json::Value::as_u64);
        assert_eq!(
            Some(asked),
            taken.and_then(|count| usize::try_from(count).ok()),
            "{case}: {last:?}"
        );
    }
}

/// Two uses that no body leads from one to the other are no recursion.
#[test]
fn a_larger_type_somebody_else_asks_for_is_taken() {
    let mut types = TypeInterner::default();
    let number = types.intern(Type::Float);
    let numbers = types.intern(Type::List(number));
    let of_t = types.intern(Type::TypeParam { name: T });
    let declared = signature(&[of_t], of_t);
    let mut instances = Instances::default();
    for ty in [number, numbers] {
        let wanted = key(
            &types,
            0,
            &[T],
            &declared,
            &[(T, ty)],
            &signature(&[ty], ty),
        );
        let id = instances.request((&types, &no_shape), wanted, None);
        assert_eq!(instances.outcome(id), Some(Outcome::Pending));
    }
}

#[test]
fn a_body_is_lowered_after_those_it_waits_for() {
    let mut types = TypeInterner::default();
    let number = types.intern(Type::Float);
    let of_t = types.intern(Type::TypeParam { name: T });
    let declared = signature(&[of_t], of_t);
    let mut instances = Instances::default();
    let ids: Vec<_> = (0..3)
        .map(|item| {
            let wanted = key(
                &types,
                item,
                &[T],
                &declared,
                &[(T, number)],
                &signature(&[number], number),
            );
            instances.request((&types, &no_shape), wanted, None)
        })
        .collect();
    let [first, second, third] = ids[..] else {
        panic!("three instances");
    };
    instances.wait(first, [second, third]);
    assert_eq!(instances.next_ready(|_| true), Some(second));
    assert!(instances.settle(second, Outcome::Body(ItemId(7))));
    assert_eq!(instances.next_ready(|_| true), Some(third));
    assert!(instances.settle(third, Outcome::Unresolved(Unresolved::DoesNotSettle)));
    assert_eq!(
        instances.next_ready(|_| true),
        Some(first),
        "both are settled"
    );
    // A body can come to nothing, once; nothing becomes one again.
    assert!(instances.settle(second, Outcome::Unresolved(Unresolved::DoesNotSettle)));
    assert!(!instances.settle(second, Outcome::Body(ItemId(8))));
}
