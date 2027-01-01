//! A value of a narrow Python type stored at a wider one, in every place that
//! stores a value.
//!
//! Each pair of types meets each place in a program of its own: one that carries
//! the erased runtime for another reason would hide a use nobody predicted. The
//! compiler refuses such a use, so emitting the program is the check, and a pair
//! whose conversion is typed may not bring the runtime in either.

use super::carrier_use_tests::{Source, carries_the_runtime, lowered};
use crate::emit_source;

/// What each program declares before the place.
const DECLARED: &str = r"
from collections.abc import Callable, Iterator, Sequence


class Animal:
    def __init__(self, name: str) -> None:
        self.name = name


class Dog(Animal):
    pass


class Cat(Animal):
    pass


";

/// A narrow type, a wider one, a value of the narrow type, and whether the
/// conversion is typed.
const PAIRS: &[(&str, &str, &str, bool)] = &[
    ("int | str", "int | str | float | None", "1", true),
    ("bool | str", "bool | str | None", "True", true),
    ("Dog | Cat", "Animal", "Dog('a')", true),
    ("Dog | Cat", "Animal | None", "Dog('a')", true),
    ("list[int] | None", "list[int] | str | None", "[1]", true),
    (
        "tuple[int, str]",
        "tuple[int | str, str | None]",
        "(1, 'a')",
        true,
    ),
    // A union of tuples as one tuple, or as an arm of another union.
    (
        "tuple[int, int] | tuple[str, int]",
        "tuple[int | str, int]",
        "(1, 1)",
        true,
    ),
    (
        "tuple[int, int] | tuple[str, int]",
        "tuple[int | str, int] | None",
        "(1, 1)",
        true,
    ),
    (
        "tuple[int, int] | tuple[str, int]",
        "tuple[int | str, int] | str",
        "(1, 1)",
        true,
    ),
    (
        "tuple[bool, None] | tuple[str, float]",
        "tuple[int | str, float | None]",
        "(True, None)",
        true,
    ),
    (
        "tuple[bool, int] | tuple[int, float]",
        "tuple[int, float]",
        "(True, 1)",
        true,
    ),
    // An arm of a class below, beside one that no assignment makes fit.
    (
        "tuple[Dog, bool] | tuple[Cat, None]",
        "tuple[Animal, int | None]",
        "(Dog('a'), True)",
        true,
    ),
    (
        "tuple[tuple[int, int], str] | tuple[tuple[str, int], str]",
        "tuple[tuple[int | str, int], str]",
        "((1, 1), 'a')",
        true,
    ),
    (
        "tuple[Dog, int] | tuple[Cat, int]",
        "tuple[Animal, int]",
        "(Dog('a'), 1)",
        true,
    ),
    // A function is told apart from the other arms by its erased copy.
    (
        "Callable[[], int] | None",
        "Callable[[], int] | str | None",
        "(lambda: 3)",
        false,
    ),
];

/// The places: `N` is the narrow type, `W` the wider one and `A` the value.
const PLACES: &[&str] = &[
    // Assigned, returned, given.
    "def f(x: N) -> None:\n    y: W = x\n    print(y is None)\n\nf(A)",
    "def f(x: N) -> W:\n    return x\n\nprint(f(A) is None)",
    "def g(y: W) -> None:\n    print(y is None)\n\ndef f(x: N) -> None:\n    g(x)\n    g(y=x)\n\nf(A)",
    "def g(*ys: W, **zs: W) -> None:\n    print(len(ys), len(zs))\n\ndef f(x: N) -> None:\n    g(x, k=x)\n\nf(A)",
    // Into a container, an item or a whole of them.
    "def f(x: N) -> None:\n    ys: list[W] = [x]\n    ys.append(x)\n    ys.insert(0, x)\n    print(len(ys))\n\nf(A)",
    "def f(xs: list[N]) -> None:\n    ys: list[W] = [x for x in xs]\n    zs: list[W] = [*xs]\n    print(len(ys), len(zs))\n\nf([A])",
    "def f(x: N) -> None:\n    ys: tuple[W, int] = (x, 1)\n    print(ys[1])\n\nf(A)",
    "def f(x: N) -> None:\n    ys: dict[str, W] = {'a': x}\n    ys['b'] = x\n    ys.setdefault('c', x)\n    print(len(ys), ys.get('d', x) is None)\n\nf(A)",
    "ys: dict[str, W] = {}\n\ndef f(x: N) -> None:\n    ys['a'] = x\n    print(len(ys))\n\nf(A)",
    // Into an instance.
    "class H:\n    def __init__(self, y: W) -> None:\n        self.y = y\n\ndef f(x: N) -> None:\n    h = H(x)\n    h.y = x\n    print(h.y is None)\n\nf(A)",
    // Out of a generator, a branch and a function value.
    "def f(xs: list[N]) -> Iterator[W]:\n    yield xs[0]\n    yield from xs\n\nprint(len(list(f([A]))))",
    "def f(x: N, y: N, c: bool) -> None:\n    z: W = x if c else y\n    print(z is None)\n\nf(A, A, True)",
    "def g(k: Callable[[], W]) -> None:\n    print(k() is None)\n\ndef f(x: N) -> None:\n    g(lambda: x)\n\nf(A)",
];

/// The places that compare the two, which a function has no rule for.
const COMPARED: &[&str] = &[
    "def f(x: N, y: W) -> None:\n    print(x == y, x != y)\n\nf(A, A)",
    "def f(x: N, ys: list[W]) -> None:\n    print(x in ys, ys.count(x))\n\nf(A, [A])",
];

/// Places a value gets to only by an erased copy: no arm says how to convert it, and
/// neither the types nor another operation of the program ask for the runtime.
const BY_VALUE: &[&str] = &[
    // Given to a method.
    "class A:\n    def go(self, k: Sequence[int | str]) -> int:\n        return len(k)\n\nclass B:\n    def go(self, k: Sequence[int | str]) -> int:\n        return 2\n\ndef f(o: A | B, x: list[int] | list[str]) -> None:\n    print(o.go(x))\n\nf(A(), [1])\nf(B(), ['a'])",
];

/// Places of an abstract collection, which hold the list they are given: none is
/// copied, erased or not.
const KEPT: &[&str] = &[
    // Into a dictionary of a function and of the module.
    "def f(x: list[int] | list[str], ys: dict[str, Sequence[int | str]]) -> None:\n    ys['a'] = x\n    print(len(ys))\n\nf([1], {})",
    "ys: dict[str, Sequence[int | str]] = {}\n\ndef f(x: list[int] | list[str]) -> None:\n    ys['a'] = x\n    print(len(ys))\n\nf([1])",
    // The values of a dictionary that is copied.
    "def f(x: dict[str, list[int] | list[str]]) -> None:\n    y: dict[str, Sequence[int | str]] = {**x}\n    print(len(y))\n\nf({'a': [1]})",
];

#[test]
fn a_value_told_by_its_erased_copy_brings_the_runtime() {
    for place in BY_VALUE {
        let mir = lowered(Source::Py, &format!("{DECLARED}{place}\n"));
        assert!(carries_the_runtime(&mir), "{place}");
        let emitted = emit_source(&mir);
        assert!(emitted.is_ok(), "{emitted:?}\n{place}");
    }
}

/// Places where a test for several classes, or the items of a tuple, tell which arm of the
/// union a value is.
const TOLD_BY_TYPE: &[&str] = &[
    // Into a dictionary of a function and of the module.
    "def f(x: Animal | int, ys: dict[str, Dog | Cat]) -> None:\n    if isinstance(x, (Dog, Cat)):\n        ys['a'] = x\n    print(len(ys))\n\nf(Dog('a'), {})",
    "ys: dict[str, Dog | Cat] = {}\n\ndef f(x: Animal | int) -> None:\n    if isinstance(x, (Dog, Cat)):\n        ys['a'] = x\n    print(len(ys))\n\nf(Dog('a'))",
    // The values of a dictionary that is copied.
    "def f(x: dict[str, tuple[int, ...] | tuple[str, int]]) -> None:\n    y: dict[str, tuple[int | str, ...]] = {**x}\n    print(len(y))\n\nf({})",
];

#[test]
fn a_value_told_by_its_type_or_kept_by_its_place_brings_no_runtime() {
    for place in TOLD_BY_TYPE.iter().chain(KEPT) {
        let mir = lowered(Source::Py, &format!("{DECLARED}{place}\n"));
        assert!(!carries_the_runtime(&mir), "{place}");
        let emitted = emit_source(&mir);
        assert!(emitted.is_ok(), "{emitted:?}\n{place}");
    }
}

/// The program that puts a pair of types in a place.
fn filled(place: &str, (narrow, wide, value): (&str, &str, &str)) -> String {
    place
        .split_inclusive(|letter: char| !letter.is_alphanumeric())
        .map(|word| {
            let name = word.trim_end_matches(|letter: char| !letter.is_alphanumeric());
            let after = word.strip_prefix(name).unwrap_or_default();
            let meant = match name {
                "N" => narrow,
                "W" => wide,
                "A" => value,
                _ => name,
            };
            format!("{meant}{after}")
        })
        .collect::<Vec<_>>()
        .concat()
}

#[test]
fn a_value_goes_to_a_wider_type_in_every_place() {
    let mut wrong = Vec::new();
    for (narrow, wide, value, is_typed) in PAIRS {
        let compared = COMPARED.iter().filter(|_| *is_typed);
        for place in PLACES.iter().chain(compared) {
            let body = filled(place, (narrow, wide, value));
            let mir = lowered(Source::Py, &format!("{DECLARED}{body}\n"));
            if let Err(error) = emit_source(&mir) {
                wrong.push(format!("{error}: {narrow} at {wide}:\n{body}"));
            } else if *is_typed && carries_the_runtime(&mir) {
                wrong.push(format!("carries the runtime: {narrow} at {wide}:\n{body}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}
