from typing import Any


class P:
    def __init__(self, v: int) -> None:
        self.v = v

    def __str__(self) -> str:
        return f"P{self.v}"

    def __repr__(self) -> str:
        return f"P(v={self.v})"


class Bad(Exception):
    pass


def same[T](a: T, b: T) -> None:
    assert a == b, a


def pair[T](a: T, b: T) -> None:
    assert a == b, (a, b)


def many(n: int, words: list[str], ages: dict[str, int], maybe: int | None, either: int | str) -> None:
    if n == 0:
        assert n == 1, n
    if n == 1:
        assert n == 0, words
    if n == 2:
        assert n == 0, ages
    if n == 3:
        assert n == 0, maybe
    if n == 4:
        assert n == 0, either
    if n == 5:
        assert n == 0, P(n)
    if n == 6:
        assert n == 0, f"n is {n}"
    if n == 7:
        assert n == 0
    if n == 8:
        assert n == 0, 1.0
    if n == 9:
        assert n == 0, None
    if n == 10:
        assert n == 0, True
    if n == 11:
        assert n == 0, {1}
    if n == 12:
        assert n == 0, (1, "a")
    if n == 13:
        assert n == 0, Bad("inner")
    assert n > 13, "last"


for i in range(15):
    try:
        many(i, ["a"], {"x": 1}, None if i == 3 else 3, "s")
        print(i, "passed")
    except AssertionError as error:
        print(i, "|", error, "|", repr(error), "|", error.args)

for call in range(6):
    try:
        if call == 0:
            same(1, 2)
        if call == 1:
            same("x", "y")
        if call == 2:
            same(1.0, 2.0)
        if call == 3:
            same([1], [2])
        if call == 4:
            pair("a", "b")
        if call == 5:
            same(P(1), P(2))
    except Exception as error:
        print(type(error).__name__, str(error), repr(error))


def told(text: str) -> str:
    print("told", text)
    return text


assert told("asked") == "asked", told("message")
try:
    assert told("asked") == "other", told("message")
except ValueError:
    print("not this one")
except AssertionError as error:
    print("this one", error)
try:
    try:
        assert False
    finally:
        print("finally")
except Exception as error:
    print(repr(error), str(error) == "")
