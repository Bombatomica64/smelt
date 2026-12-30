"""A `match` asks its subject for its class: a tuple, a frozen set, or what an optional holds."""

from typing import Any


def which(value: frozenset[int] | set[int] | list[int]) -> str:
    match value:
        case frozenset():
            return "frozenset"
        case set():
            return "set"
        case list():
            return "list"


def any_of(value: Any) -> str:
    match value:
        case set():
            return "set"
        case frozenset(held):
            return f"frozenset {len(held)}"
        case tuple():
            return "tuple"
        case _:
            return "other"


def of(value: frozenset[int]) -> str:
    match value:
        case frozenset() as held if len(held) > 1:
            return "many"
        case frozenset(held):
            return f"one {sorted(held)}"


def of_set(value: set[int]) -> str:
    match value:
        case set(held):
            return f"set {sorted(held)}"


def of_tuple(value: tuple[int, ...]) -> str:
    match value:
        case tuple():
            return "tuple"
    return "none"


class Holder:
    def __init__(self, parts: tuple[int, ...]) -> None:
        self.parts = parts


def seq(value: tuple[int, ...]) -> str:
    match value:
        case (1, *rest):
            return f"rest {rest}"
        case [a, b]:
            return f"two {a} {b}"
        case ():
            return "none"
        case other:
            return f"other {other}"


def held(value: Holder) -> str:
    match value:
        case Holder(parts=(first, *_)):
            return f"first {first}"
        case Holder(parts=tuple()):
            return "tuple"
        case _:
            return "no"


def pair(value: tuple[tuple[int, ...], str]) -> str:
    match value:
        case (tuple() as t, "a"):
            return f"a {t}"
        case ((x, y), _):
            return f"{x} {y}"
        case _:
            return "no"


def maybe(value: tuple[int, ...] | None) -> str:
    match value:
        case None:
            return "None"
        case (a,):
            return f"one {a}"
        case tuple(t):
            return f"t {t}"


def whole(value: tuple[int, ...]) -> tuple[int, ...]:
    match value:
        case same:
            return same


class Own:
    def __init__(self, n: int) -> None:
        self.n = n


def maybe_frozen(value: frozenset[int] | None) -> str:
    match value:
        case frozenset(held):
            return f"f {sorted(held)}"
        case _:
            return "no"


def maybe_own(value: Own | None) -> str:
    match value:
        case Own(n=n):
            return f"o {n}"
        case _:
            return "no"


def maybe_list(value: list[int] | None) -> str:
    match value:
        case [a, *_]:
            return f"l {a}"
        case _:
            return "no"


def maybe_first(value: tuple[int, ...] | None) -> str:
    match value:
        case (a, *_):
            return f"t {a}"
        case _:
            return "no"


print(which(frozenset({1})), which({1}), which([1]))
print(any_of(frozenset({1})), any_of({1}), any_of((1,)), any_of("a"))
print(of(frozenset({1})), of(frozenset({1, 2})), of_set({3}), of_tuple((1, 2)))
print(seq((1, 2, 3)), seq((4, 5)), seq(()), seq((7, 8, 9)))
print(held(Holder((1, 2))), held(Holder(())))
print(pair(((1, 2), "a")), pair(((1, 2), "b")), pair(((), "b")))
print(maybe(None), maybe((1,)), maybe((1, 2)), whole((1, 2)))
print(
    maybe_frozen(frozenset({1})),
    maybe_frozen(None),
    maybe_own(Own(3)),
    maybe_own(None),
    maybe_list([1]),
    maybe_list(None),
    maybe_first((5, 6)),
    maybe_first(None),
)
