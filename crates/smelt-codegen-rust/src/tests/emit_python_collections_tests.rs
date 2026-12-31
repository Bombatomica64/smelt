//! Generated Rust for Python dicts, lists and sets.

use super::*;

/// `list.copy()` is a new list. Old expectation: `values.fresh_copy()`. New
/// (Dec 11, last-read buffer reuse): `values` is never read again, so the copy
/// takes its buffer when no other handle holds it (`into_owned_vec`) and copies
/// otherwise; either way `copied` is a new list with the same items.
#[test]
fn emits_python_list_copy_method() {
    let source = source_for_py(
        r"
def run() -> list[int]:
    values: list[int] = [1, 2]
    copied: list[int] = values.copy()
    return copied
",
    );

    assert_eq!(
        rust_fn(&source, "run"),
        r"fn run() -> SmeltList<SmeltPyInt> {
let values: SmeltList<SmeltPyInt> = SmeltList::from({ let smelt_list_items: Vec<SmeltPyInt> = vec![SmeltPyInt::Small(1), SmeltPyInt::Small(2)]; smelt_list_items });
let copied: SmeltList<SmeltPyInt> = SmeltList::from(values.into_owned_vec());
return copied;
}"
    );
}

#[test]
fn emits_python_container_constructors() {
    let source = source_for_py(
        r#"
def run() -> None:
    values: list[int] = [1, 2]
    copied_values: list[int] = list(values)
    value_tuple: tuple[int, int] = tuple(values)
    empty_values: list[int] = list()
    value_set: set[int] = set(values)
    items: set[int] = {1, 2}
    copied_items: set[int] = set(items)
    empty_items: set[int] = set()
    names: dict[str, int] = {"Ada": 1}
    copied_names: dict[str, int] = dict(names)
    empty_names: dict[str, int] = dict()
    pairs: list[tuple[str, int]] = [("Ada", 1)]
    pair_names: dict[str, int] = dict(pairs)
    item_list: list[int] = list(items)
    name_keys: list[str] = list(names)
    coords: tuple[int, int] = (1, 2)
    coord_list: list[int] = list(coords)
    coord_set: set[int] = set(coords)
    print(copied_values, empty_values, empty_items, empty_names)
"#,
    );

    assert_eq!(
        rust_fn(&source, "run"),
        r#"fn run() -> () {
let values: SmeltList<SmeltPyInt> = SmeltList::from({ let smelt_list_items: Vec<SmeltPyInt> = vec![SmeltPyInt::Small(1), SmeltPyInt::Small(2)]; smelt_list_items });
let copied_values: SmeltList<SmeltPyInt> = values.fresh_copy();
let value_tuple: (SmeltPyInt, SmeltPyInt) = { let smelt_tuple_items = values.clone(); if smelt_tuple_items.len() != 2 { panic!("tuple() length mismatch"); } (smelt_tuple_items.borrow()[0].clone(), smelt_tuple_items.borrow()[1].clone()) };
let empty_values: SmeltList<SmeltPyInt> = SmeltList::from({ let smelt_list_items: Vec<SmeltPyInt> = vec![]; smelt_list_items });
let value_set: SmeltPrimSet<SmeltPyInt> = values.borrow().iter().cloned().collect::<SmeltPrimSet<_>>();
let items: SmeltPrimSet<SmeltPyInt> = SmeltPrimSet::from([SmeltPyInt::Small(1), SmeltPyInt::Small(2)]);
let copied_items: SmeltPrimSet<SmeltPyInt> = items.fresh_copy();
let empty_items: SmeltPrimSet<SmeltPyInt> = SmeltPrimSet::new();
let names: SmeltRecord<String, SmeltPyInt> = SmeltRecord::from([("Ada".to_owned(), SmeltPyInt::Small(1))]);
let copied_names: SmeltRecord<String, SmeltPyInt> = names.iter().collect::<SmeltRecord<_, _>>();
let empty_names: SmeltRecord<String, SmeltPyInt> = SmeltRecord::from([]);
let _smelt_tmp_29: (String, SmeltPyInt) = ("Ada".to_owned(), SmeltPyInt::Small(1));
let pairs: SmeltList<(String, SmeltPyInt)> = SmeltList::from({ let smelt_list_items: Vec<(String, SmeltPyInt)> = vec![_smelt_tmp_29]; smelt_list_items });
let pair_names: SmeltRecord<String, SmeltPyInt> = pairs.borrow().iter().cloned().collect::<SmeltRecord<String, SmeltPyInt>>();
let item_list: SmeltList<SmeltPyInt> = Into::<SmeltList<_>>::into(items.into_iter().collect::<Vec<_>>());
let name_keys: SmeltList<String> = Into::<SmeltList<_>>::into(names.keys().collect::<Vec<_>>());
let coords: (SmeltPyInt, SmeltPyInt) = (SmeltPyInt::Small(1), SmeltPyInt::Small(2));
let coord_list: SmeltList<SmeltPyInt> = Into::<SmeltList<_>>::into(vec![coords.clone().0.clone(), coords.clone().1.clone()]);
let coord_set: SmeltPrimSet<SmeltPyInt> = SmeltPrimSet::from([coords.0.clone(), coords.1.clone()]);
let _ = { smelt_print(format_args!("{} {} {} {}\n", SmeltPyRepr::py_repr(&copied_values), SmeltPyRepr::py_repr(&empty_values), SmeltPyRepr::py_repr(&empty_items), SmeltPyRepr::py_repr(&empty_names))); };
return;
}"#
    );
}

/// Two arms may give one integer (an enum its place, a number its value), so a key
/// that is a union answers none.
#[test]
fn a_union_of_python_passes_on_no_integer_of_its_arms() {
    let source = source_for_py(
        "from enum import Enum\n\n\nclass Color(Enum):\n    RED = 0\n\n\ndef held(xs: list[Color | int]) -> int:\n    return len(set(xs))\n\n\nprint(held([Color.RED, 0]))\n",
    );
    let start = source.find("SmeltKey for SmeltUnion");
    let rest = start.and_then(|at| source.get(at..)).unwrap_or_default();
    let key = rest.split("\n}").next().unwrap_or_default();
    assert!(key.contains("fn same_key"), "{key}");
    assert!(!key.contains("integer_key"), "{key}");
}

/// `set(tuple)` builds the container its `set[...]` slot declares. A tuple of
/// `float` is a `set[float]`, which is `SmeltJsSet<f64>` (an `f64` has no
/// `Eq + Hash`, so it cannot key the hashed `SmeltPrimSet`). The `str` tuple
/// beside it keeps the hashed container.
#[test]
fn python_set_of_tuple_builds_the_declared_set_container() {
    let source = source_for_py(
        r#"
def run() -> None:
    coords: tuple[float, float] = (1.5, 2.5)
    coord_set: set[float] = set(coords)
    names: tuple[str, str] = ("a", "b")
    name_set: set[str] = set(names)
"#,
    );

    assert_eq!(
        rust_fn(&source, "run"),
        r#"fn run() -> () {
let coords: (f64, f64) = (1.5, 2.5);
let coord_set: SmeltJsSet<f64> = SmeltJsSet::from([coords.0.clone(), coords.1.clone()]);
let names: (String, String) = ("a".to_owned(), "b".to_owned());
let name_set: SmeltPrimSet<String> = SmeltPrimSet::from([names.0.clone(), names.1.clone()]);
return;
}"#
    );
}

#[test]
fn emits_python_dict_get_method() {
    let source = source_for_py(
        r#"
def run() -> None:
    mapping: dict[str, int] = {"a": 1}
    maybe: int | None = mapping.get("a")
    fallback: int = mapping.get("b", 0)
"#,
    );

    assert_eq!(
        rust_fn(&source, "run"),
        r#"fn run() -> () {
let mapping: SmeltRecord<String, SmeltPyInt> = SmeltRecord::from([("a".to_owned(), SmeltPyInt::Small(1))]);
let maybe: Option<SmeltPyInt> = mapping.get(&"a".to_owned());
let fallback: SmeltPyInt = mapping.get(&"b".to_owned()).unwrap_or(SmeltPyInt::Small(0));
return;
}"#
    );
}

#[test]
fn emits_python_dict_setdefault_method() {
    let source = source_for_py(
        r#"
def run() -> None:
    mapping: dict[str, int] = {"a": 1}
    value: int = mapping.setdefault("b", 2)
"#,
    );

    assert_eq!(
        rust_fn(&source, "run"),
        r#"fn run() -> () {
let mapping: SmeltRecord<String, SmeltPyInt> = SmeltRecord::from([("a".to_owned(), SmeltPyInt::Small(1))]);
let value: SmeltPyInt = { if let Some(smelt_value) = mapping.get(&"b".to_owned()) { smelt_value } else { let smelt_default = SmeltPyInt::Small(2); mapping.insert("b".to_owned(), smelt_default.clone()); smelt_default } };
return;
}"#
    );
}

#[test]
fn emits_python_dict_copy_method() {
    let source = source_for_py(
        r#"
def run() -> None:
    mapping: dict[str, int] = {"a": 1}
    copied: dict[str, int] = mapping.copy()
"#,
    );

    assert_eq!(
        rust_fn(&source, "run"),
        r#"fn run() -> () {
let mapping: SmeltRecord<String, SmeltPyInt> = SmeltRecord::from([("a".to_owned(), SmeltPyInt::Small(1))]);
let copied: SmeltRecord<String, SmeltPyInt> = mapping.iter().collect::<SmeltRecord<_, _>>();
return;
}"#
    );
}

#[test]
fn emits_python_ternary_expression() {
    let source = source_for_py(
        r"
def choose(flag: bool, left: int, right: int) -> int:
    return left if flag else right
",
    );

    assert_eq!(
        rust_fn(&source, "choose"),
        r"fn choose(flag: bool, left: SmeltPyInt, right: SmeltPyInt) -> SmeltPyInt {
let mut _smelt_tmp_3: SmeltPyInt;
let _smelt_tmp_3: SmeltPyInt = if flag { left } else { right };
return _smelt_tmp_3;
}"
    );
}
