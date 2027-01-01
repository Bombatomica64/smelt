from enum import IntEnum, StrEnum
from typing import Any, NamedTuple


class L(IntEnum):
    ONE = 1
    TWO = 2
    def __hash__(self) -> int:
        return 7


class S(StrEnum):
    A = "a"
    def __hash__(self) -> int:
        return 9


class E(IntEnum):
    ONE = 1
    def __eq__(self, other: object) -> bool:
        return False


class Plain(IntEnum):
    ONE = 1


class Same(IntEnum):
    ONE = 1
    def __hash__(self) -> int:
        return int(self.value)


class T(NamedTuple):
    a: int
    def __hash__(self) -> int:
        return 5


class N(NamedTuple):
    a: int
    def __eq__(self, other: object) -> bool:
        return True


class NoHash(NamedTuple):
    a: int
    __hash__ = None

    def __eq__(self, other: object) -> bool:
        return True


class P(NamedTuple):
    a: int


def key(x: Any) -> int:
    return hash(x)


def either(x: L | int) -> int:
    return hash(x)


def maybe(x: L | None) -> int:
    return hash(x)


def other(x: L | Plain | str) -> int:
    return hash(x)


def refused(x: Any) -> None:
    try:
        print(hash(x))
    except TypeError as e:
        print("TypeError", e)


def main() -> None:
    print(hash(L.ONE), key(L.TWO), either(L.ONE), either(3), maybe(L.ONE), other(L.ONE), other(Plain.ONE))
    print(hash(S.A), key(S.A), hash(Plain.ONE), key(Plain.ONE))
    print(hash(T(1)), key(T(1)), hash((L.ONE, 1)) == hash((7, 1)), hash((T(1),)) == hash((5,)))
    print(hash(P(1)) == hash((1,)), key(P(1)) == hash(P(1)))
    try:
        print(hash(E.ONE))
    except TypeError as e:
        print("TypeError", e)
    try:
        print(hash(N(1)))
    except TypeError as e:
        print("TypeError", e)
    refused(E.ONE)
    refused(N(1))
    refused(NoHash(1))
    refused(None)


main()


def more() -> None:
    k = {N(1): "x"}
    print(k[N(1)], hash(N(1)) == hash((1,)))
    s: set[Any] = {N(1)}
    print(N(1) in s)


more()


def keys() -> None:
    d: dict[Any, str] = {L.ONE: "x"}
    print(d.get(L.ONE), d.get(1), L.ONE in d, 1 in d, L.TWO in d)
    e: dict[Any, str] = {Same.ONE: "x"}
    print(e.get(Same.ONE), e.get(1))
    s: set[Any] = {L.ONE, 1, 2}
    print(len(s))
    f: dict[L, str] = {L.ONE: "x", L.TWO: "y"}
    print(f[L.ONE], f.get(L.TWO))


keys()
