"""`isinstance` and `type(x).__name__` of a value whose type is a type parameter."""

from collections.abc import Callable, Iterator
from enum import Enum
from typing import TypeVar

T = TypeVar("T")
N = TypeVar("N", int, float)


class Shape:
    def __init__(self, size: int) -> None:
        self.size = size

    def area(self) -> int:
        return self.size


class Square(Shape):
    def area(self) -> int:
        return self.size * self.size


class Token:
    def __init__(self, text: str) -> None:
        self.text = text


class Word(Token):
    def __init__(self, text: str, weight: int) -> None:
        super().__init__(text)
        self.weight = weight


class Color(Enum):
    RED = 1
    BLUE = 2


S = TypeVar("S", bound=Shape)


def kind(value: T) -> str:
    if isinstance(value, bool):
        return "bool"
    if isinstance(value, int):
        return "int"
    if isinstance(value, (float, str)):
        return "float or str"
    if isinstance(value, list):
        return "list"
    if isinstance(value, dict):
        return "dict"
    if isinstance(value, set):
        return "set"
    if isinstance(value, tuple):
        return "tuple"
    return "other"


def name_of(value: T) -> str:
    return type(value).__name__


def kinds() -> None:
    print(kind(3), kind(10**30), kind(True), kind(2.5), kind("a"), kind(None))
    print(kind([1]), kind({"a": 1}), kind({1}), kind((1, "a")), kind({1.5}))
    print(name_of(3), name_of(True), name_of(2.5), name_of("a"), name_of(None))
    print(name_of([1]), name_of({"a": 1}), name_of(Square(2)), name_of(Color.RED))


def increment(value: T, by: int) -> int:
    if isinstance(value, int):
        return value + by
    return -1


def first_number(value: N) -> str:
    return "int" if isinstance(value, int) else "float"


def forwarded(value: T) -> int:
    return increment(value, 10)


def same(value: T) -> T:
    if isinstance(value, int) and value > 1:
        print("above one")
    return value


def reads() -> None:
    print(increment(3, 1), increment("a", 1), increment(10**20, 1), increment(True, 1))
    print(first_number(1), first_number(1.5), forwarded(4), forwarded(4.5))
    print(same(True), same(5), same("b"))


def members() -> None:
    either: int | str = 3
    other: int | str = "a"
    print(increment(either, 1), increment(other, 1))
    maybe: int | None = None
    print(kind(maybe), kind(either), kind(other))


def grow(value: T) -> T:
    if isinstance(value, Shape):
        value.size += 1
    return value


def area(value: S) -> str:
    if isinstance(value, Square):
        return "square " + str(value.area())
    return "another shape"


def weight(value: T) -> int:
    return value.weight if isinstance(value, Word) else 0


def classes() -> None:
    word: Token = Word("w", 7)
    print(weight(word), weight(Token("t")), weight("w"))
    shape = Shape(2)
    print(grow(shape) is shape, shape.size, area(shape))
    square: Shape = Square(3)
    grow(square)
    print(square.size, area(square), isinstance(square, Square), name_of(square))
    print(kind(shape), kind(Color.BLUE))


def optional(value: T | None) -> str:
    if value is None:
        return "none"
    if isinstance(value, int):
        return "int " + str(value + 1)
    return "other"


def replaced(value: T, other: T) -> int:
    if isinstance(value, int):
        before = value + 1
        value = other
        if isinstance(value, int):
            return before * 100 + value
    return 0


def kept() -> None:
    print(optional(3), optional("a"))
    print(replaced(1, 5), replaced("a", "b"))


def total(first: list[T], second: list[T]) -> int:
    result = 0
    for item in first:
        if isinstance(item, int):
            result += item
    for item in second:
        if not isinstance(item, int):
            continue
        result += item * 10
    return result + sum(item for item in first if isinstance(item, int) and item > 1)


def lengths(items: list[T]) -> dict[str, int]:
    return {item: len(item) for item in items if isinstance(item, str)}


def picked(items: list[T]) -> tuple[list[int], set[str]]:
    numbers: list[int] = [item for item in items if isinstance(item, int)]
    return (numbers, {item for item in items if isinstance(item, str)})


def boxed(value: T) -> dict[str, list[int]]:
    if isinstance(value, int):
        return {"pair": [value, value + 1]}
    return {}


def apply(step: Callable[[int], int]) -> int:
    return step(10)


def closures(value: T) -> int:
    if isinstance(value, int):

        def inner() -> int:
            return value * 2

        return apply(lambda n: n + value) + inner()
    return apply(lambda n: n - value if isinstance(value, int) else n)


def only_nested(value: T) -> bool:
    def inner() -> bool:
        return isinstance(value, int)

    return inner()


def asked(value: T) -> str:
    whole: Callable[[T], bool] = lambda v: isinstance(v, int)
    named: Callable[[T], str] = lambda v: type(v).__name__
    read: Callable[[T], str] = lambda v: v.lower() if isinstance(v, str) else "no text"
    return f"{whole(value)} {named(value)} {read(value)}"


def checked(value: T) -> int:
    assert isinstance(value, int)
    return value * 2


def countdown(value: T) -> Iterator[int]:
    left = 2
    while isinstance(value, int) and left > 0:
        yield value + left
        left -= 1


def flow() -> None:
    print(total([1, 2], [3]), total(["a"], ["b"]))
    print(lengths(["ab", "c"]), lengths([1]))
    print(picked([1, 2]), picked(["a"])[1], boxed(3), boxed("a"))
    print(closures(5), closures("a"), checked(4))
    print(asked(5), asked(True), asked("AB"), asked(2.5))
    print(only_nested(True), only_nested("a"))
    print(list(countdown(1)), list(countdown("a")))
    try:
        print(checked("a"))
    except AssertionError:
        print("not an int")


def raising(step: int) -> int:
    if step == 0:
        raise ValueError("v")
    if step == 1:
        raise KeyError("k")
    return 1 // 0


def raised() -> None:
    for step in range(3):
        try:
            raising(step)
        except (ValueError, KeyError) as error:
            print("first", type(error).__name__)
        except (ZeroDivisionError, TypeError) as error:
            print("second", type(error).__name__, error)


kinds()
reads()
members()
classes()
kept()
flow()
raised()
