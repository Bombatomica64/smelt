//! A Python `bool` stored where an `int` is declared.

use std::fs;

use crate::common::{BUILD, TempProject, TestResult, ensure, smelt_in};
use crate::verified_program;

/// A line of the runtime's `int` that only its arm for a `bool` has. The arm's
/// own declaration is no such line: other enums declare one like it.
const ARM: &str = "Self::Bool(flag) => Some(*flag as i64)";

/// The project of one of [`ONE_WAY_IN`].
const MANIFEST: &str = "[project]\nname = \"way-in\"\nversion = \"0.1.0\"\n\n[sources]\nentries = [\"src/main.py\"]\n\n[output]\ntarget = \"./dist\"\ncrate-name = \"way_in\"\nbuild = false\n";

/// Programs that put a `bool` in an `int` in exactly one place.
const ONE_WAY_IN: &[(&str, &str)] = &[
    (
        "local",
        r"n: int = True
print(n)
",
    ),
    (
        "global store",
        r"n: int = 5
n = True
print(n)
",
    ),
    (
        "argument",
        r"def f(n: int) -> None:
    print(n)


f(True)
",
    ),
    (
        "default",
        r"def f(n: int = True) -> None:
    print(n)


f()
",
    ),
    (
        "field",
        r"class P:
    def __init__(self) -> None:
        self.n: int = True


print(P().n)
",
    ),
    (
        "field store",
        r"class P:
    def __init__(self) -> None:
        self.n: int = 1


p = P()
p.n = True
print(p.n)
",
    ),
    (
        "append",
        r"xs: list[int] = [1]
xs.append(True)
print(xs)
",
    ),
    (
        "insert",
        r"xs: list[int] = [1]
xs.insert(0, True)
print(xs)
",
    ),
    (
        "extend",
        r"xs: list[int] = [1]
xs.extend([True])
print(xs)
",
    ),
    (
        "item store",
        r"xs: list[int] = [1]
xs[0] = True
print(xs)
",
    ),
    (
        "list item",
        r"xs: list[int] = [1, True]
print(xs)
",
    ),
    (
        "nested item",
        r"xs: list[list[int]] = [[1], [True]]
print(xs)
",
    ),
    (
        "dict value",
        r#"d: dict[str, int] = {"a": True}
print(d)
"#,
    ),
    (
        "dict key",
        r#"d: dict[int, str] = {True: "a"}
print(d)
"#,
    ),
    (
        "dict store",
        r#"d: dict[str, int] = {}
d["a"] = True
print(d)
"#,
    ),
    (
        "key store",
        r#"d: dict[int, str] = {}
d[True] = "a"
print(d)
"#,
    ),
    (
        "setdefault",
        r#"d: dict[str, int] = {}
d.setdefault("a", True)
print(d)
"#,
    ),
    (
        "get default",
        r#"d: dict[str, int] = {}
print(d.get("a", True))
"#,
    ),
    (
        "set item",
        r"s: set[int] = {True}
print(s)
",
    ),
    (
        "set add",
        r"s: set[int] = set()
s.add(True)
print(s)
",
    ),
    (
        "tuple item",
        r#"p: tuple[int, str] = (True, "a")
print(p)
"#,
    ),
    (
        "local part",
        r#"def flags() -> tuple[bool, str]:
    return (True, "a")


p: tuple[int, str] = flags()
print(p)
"#,
    ),
    (
        "optional",
        r"n: int | None = True
print(n)
",
    ),
    (
        "optional argument",
        r"def f(n: int | None) -> None:
    print(n)


f(True)
",
    ),
    (
        "comprehension",
        r"xs: list[int] = [n > 1 for n in [1, 2]]
print(xs)
",
    ),
    (
        "conditional",
        r"b = 3 > 2
n: int = 5 if not b else b
print(n)
",
    ),
    (
        "type argument",
        r#"from typing import TypeVar

T = TypeVar("T")


def pick(a: T, b: T) -> T:
    return b


print(pick(1, True))
"#,
    ),
    (
        "tested",
        r#"from typing import TypeVar

T = TypeVar("T")


def show(v: T) -> None:
    if isinstance(v, int):
        n: int = v
        print(n)


show(True)
"#,
    ),
    (
        "callback",
        r"from typing import Callable


def run(f: Callable[[int], None]) -> None:
    f(True)


def show(n: int) -> None:
    print(n)


run(show)
",
    ),
    (
        "unpacked",
        r"a, b = 1, 2
a = b > 1
print(a)
",
    ),
    (
        "field part",
        r#"class P:
    def __init__(self, p: tuple[int, str]) -> None:
        self.p = p


def flags() -> tuple[bool, str]:
    return (True, "a")


print(P(flags()).p)
"#,
    ),
    (
        "append part",
        r#"def flags() -> tuple[bool, str]:
    return (True, "a")


xs: list[tuple[int, str]] = []
xs.append(flags())
print(xs)
"#,
    ),
    (
        "dataclass",
        r"from dataclasses import dataclass


@dataclass
class P:
    n: int


print(P(True))
",
    ),
    (
        "dataclass default",
        r"from dataclasses import dataclass


@dataclass
class P:
    n: int = True


print(P())
",
    ),
    (
        "yielded",
        r"from typing import Iterator


def g() -> Iterator[int]:
    yield True


for n in g():
    print(n)
",
    ),
    (
        "keyword",
        r"def f(n: int, m: int = 2) -> None:
    print(n, m)


f(1, m=True)
",
    ),
    (
        "rest",
        r"def f(*ns: int) -> None:
    print(ns)


f(1, True)
",
    ),
    (
        "method",
        r"class P:
    def m(self, n: int) -> None:
        print(n)

    @classmethod
    def c(cls, n: int) -> None:
        print(n)

    @staticmethod
    def s(n: int) -> None:
        print(n)


P().m(True)
",
    ),
    (
        "classmethod",
        r"class P:
    def m(self, n: int) -> None:
        print(n)

    @classmethod
    def c(cls, n: int) -> None:
        print(n)

    @staticmethod
    def s(n: int) -> None:
        print(n)


P.c(True)
",
    ),
    (
        "staticmethod",
        r"class P:
    def m(self, n: int) -> None:
        print(n)

    @classmethod
    def c(cls, n: int) -> None:
        print(n)

    @staticmethod
    def s(n: int) -> None:
        print(n)


P.s(True)
",
    ),
    (
        "constructor",
        r"class P:
    def __init__(self, n: int) -> None:
        self.n = n


print(P(True).n)
",
    ),
    (
        "constructor keyword",
        r"class P:
    def __init__(self, n: int) -> None:
        self.n = n


print(P(n=True).n)
",
    ),
    (
        "super init",
        r"class P:
    def __init__(self, n: int) -> None:
        self.n = n


class Q(P):
    def __init__(self) -> None:
        super().__init__(True)


print(Q().n)
",
    ),
    (
        "super method",
        r"class P:
    def m(self, n: int) -> None:
        print(n)


class Q(P):
    def m(self, n: int) -> None:
        super().m(True)


Q().m(3)
",
    ),
    (
        "cls call",
        r#"class P:
    def __init__(self, n: int) -> None:
        self.n = n

    @classmethod
    def make(cls) -> "P":
        return cls(True)


print(P.make().n)
"#,
    ),
    (
        "union method",
        r#"class A:
    def m(self, n: int) -> None:
        print("a", n)


class B:
    def m(self, n: int) -> None:
        print("b", n)


def f(v: A | B) -> None:
    v.m(True)


f(A())
f(B())
"#,
    ),
    (
        "protocol",
        r"from typing import Protocol


class R(Protocol):
    def m(self, n: int) -> None: ...


class A:
    def m(self, n: int) -> None:
        print(n)


def f(v: R) -> None:
    v.m(True)


f(A())
",
    ),
    (
        "kwargs",
        r"def f(**ns: int) -> None:
    print(ns)


f(a=True)
",
    ),
    (
        "lambda",
        r"from typing import Callable

show: Callable[[int], str] = lambda n: str(n)
print(show(True))
",
    ),
    (
        "named tuple",
        r"from typing import NamedTuple


class P(NamedTuple):
    n: int


print(P(True))
",
    ),
    (
        "list add assign",
        r"xs: list[int] = [1]
xs += [True]
print(xs)
",
    ),
    (
        "extend list",
        r"flags = [True, False]
xs: list[int] = [1]
xs.extend(flags)
print(xs)
",
    ),
    (
        "global in function",
        r"n: int = 5


def f() -> None:
    global n
    n = True


f()
print(n)
",
    ),
    (
        "async argument",
        r"import asyncio


async def f(n: int) -> None:
    print(n)


asyncio.run(f(True))
",
    ),
    (
        "method part",
        r#"class P:
    def m(self, p: tuple[int, str]) -> None:
        print(p)


def flags() -> tuple[bool, str]:
    return (True, "a")


P().m(flags())
"#,
    ),
    (
        "dict comprehension",
        r#"d: dict[str, int] = {k: k == "a" for k in ["a", "b"]}
print(d)
"#,
    ),
    (
        "set comprehension",
        r"s: set[int] = {n > 1 for n in [1]}
print(s)
",
    ),
    (
        "conditional argument",
        r"def f(n: int) -> None:
    print(n)


b = 3 > 2
f(5 if not b else b)
",
    ),
];

/// Behaviour, against `CPython`: a `bool` passed, returned, assigned, appended,
/// inserted and stored in a field, an item, a dict, a set, a tuple and an
/// optional stays that `bool` for `print`, `str`, `repr`, a format, `json`,
/// `type`, `isinstance`, `is` and `not`; `&`, `|` and `^` of two answer one;
/// every other operator, `sum` and `int(..)` answer a number; `True` and `1`
/// are one dict key and one set item, and the first of them stays.
#[test]
fn a_bool_in_an_int_slot_is_still_a_bool() -> TestResult {
    let program = verified_program("bool_in_an_int")?;
    ensure(program.contains(ARM), "the `int` has no arm for a `bool`")
}

/// Behaviour, against `CPython`: the ways into an `int` that are no plain store:
/// a type argument two arguments agree on, a comprehension, a default, a
/// conditional, a nested display, an `Any` read as an `int`, `get` and
/// `setdefault`; then a `bool` looked up among `int`s and used as an index.
#[test]
fn a_bool_reaches_an_int_by_every_way_in() -> TestResult {
    verified_program("bool_reaches_an_int").map(drop)
}

/// Behaviour, against `CPython`: a tuple, a list and an optional of `bool`s
/// stored where one of `int`s is declared. `calls() is True` runs the call once.
#[test]
fn bools_inside_a_value_stay_bools() -> TestResult {
    verified_program("bool_inside_a_container_of_ints").map(drop)
}

/// Behaviour, against `CPython`: every arithmetic and bitwise operator on two
/// `bool`s, and on one beside an `int`, a `float`, a `str` and a list.
#[test]
fn arithmetic_of_bools() -> TestResult {
    verified_program("bool_arithmetic").map(drop)
}

/// Behaviour, against `CPython`: `json.dumps` of a dict keyed by an `int` and
/// by a `bool`.
#[test]
fn json_keys_that_are_numbers() -> TestResult {
    verified_program("json_keys").map(drop)
}

/// Type preservation: a program that stores no `bool` in an `int` keeps the
/// two-armed `int`, and its static types answer what the other one asks when it
/// runs.
#[test]
fn an_int_no_bool_reaches_has_no_arm_for_one() -> TestResult {
    let program = verified_program("bool_beside_ints")?;
    ensure(
        !program.contains(ARM) && !program.contains(".plain()"),
        "an `int` that holds no `bool` pays for one",
    )?;
    ensure(
        !program.contains("is_builtin"),
        "a static type's class is asked when the program runs",
    )
}

/// Every way in is seen by itself. A program with two of them gets the arm from
/// either, and so hides a way that would store `1`.
#[test]
fn each_way_in_alone_keeps_the_bool() -> TestResult {
    let mut lost = Vec::new();
    for (name, source) in ONE_WAY_IN {
        let project = TempProject::new()?;
        let root = project.path();
        fs::create_dir_all(root.join("src"))?;
        fs::write(root.join("src/main.py"), source)?;
        fs::write(root.join("Smelt.toml"), MANIFEST)?;
        smelt_in(root, BUILD)?;
        let mut has_arm = false;
        for entry in fs::read_dir(root.join("dist/src"))? {
            has_arm |= fs::read_to_string(entry?.path())?.contains(ARM);
        }
        if !has_arm {
            lost.push(*name);
        }
    }
    ensure(lost.is_empty(), format!("stored as a number: {lost:?}"))
}
