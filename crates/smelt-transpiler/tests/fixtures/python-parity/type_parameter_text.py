"""The Python text of a value of a type parameter: `print`, `str`, `repr`, an
f-string, `%s` and an exception's arguments."""

from dataclasses import dataclass
from typing import Callable, TypeVar

T = TypeVar("T")
U = TypeVar("U")


@dataclass
class Point:
    x: int
    y: float


class Named:
    def __init__(self, name: str) -> None:
        self.name = name

    def __str__(self) -> str:
        return f"<{self.name}>"

    def __repr__(self) -> str:
        return f"Named({self.name!r})"


def show(x: T) -> T:
    print(x)
    return x


def texts(x: T) -> str:
    return str(x) + "|" + repr(x) + "|" + f"{x}" + "|" + f"{x!r}" + "|" + "%s %r" % (x, x)


def several(x: T, y: U) -> None:
    print(x, y, sep="/", end="!\n")
    print(x, y)


def maybe(x: T | None) -> str:
    return f"{x} {x!r}"


def items(xs: list[T]) -> str:
    print(xs)
    return str(xs)


def pair(x: T, y: U) -> str:
    print((x, y))
    return f"{(x, y)}"


def entries(d: dict[str, T]) -> str:
    print(d)
    return str(d)


def failing(x: T) -> None:
    raise ValueError(x)


def failing_two(x: T, y: U) -> None:
    raise KeyError(x, y)


def through(x: T) -> str:
    write: Callable[[T], str] = lambda v: f"[{v}]"
    return write(x)


def nested(x: T) -> str:
    def inner() -> str:
        return f"{x}"

    return inner()


def join(xs: list[T], sep: str) -> str:
    return sep.join(str(x) for x in xs)


def joined(xs: list[T]) -> str:
    return ", ".join([repr(x) for x in xs])


def as_texts(xs: list[T]) -> list[str]:
    return [f"<{x}>" for x in xs]


def mapped(xs: list[T], f: Callable[[T], U]) -> list[U]:
    out: list[U] = []
    for x in xs:
        y = f(x)
        print(x, "->", y)
        out.append(y)
    return out


def logged(name: str, value: T) -> T:
    print(f"{name}={value}")
    return value


def outer(value: T) -> T:
    return logged("outer", value)


def either(x: T, flag: bool) -> T | str:
    if flag:
        return x
    return "no"


def nestlist(xs: list[list[T]]) -> str:
    return str(xs)


def as_float(n: int) -> float:
    return n * 1.0


def above(n: int) -> bool:
    return n > 2


def listed(n: int) -> list[int | None]:
    return [n, None]


def fun(f: Callable[[int], T]) -> T:
    result = f(3)
    print("got", result)
    return result


def seen(x: T, seen_values: set[T]) -> None:
    print(x in seen_values)


def padded(x: T) -> str:
    return f"{x!s:>6}|{x!r:<6}|"


def scalars_and_containers() -> None:
    show(True)
    show(2.0)
    show(2)
    show("a")
    show(None)
    show([1.0, 2.0])
    show({"a": True})
    show((1, "b", 2.5))
    show(Point(1, 2.0))
    show(Named("n"))
    print(texts(True), texts(2.0), texts(2), texts("a'b"), texts(Named("q")))
    print(texts([True, None]), texts((1.0,)), texts({1: 2.0}))
    several(True, 1.0)
    several("a", None)
    print(maybe(True), maybe(3.0), maybe("s"))
    print(items([True, False]), items([1.0]), items(["a"]), items([Named("z")]))
    print(pair(True, 2.0), pair("a", Named("k")))
    print(entries({"a": True}), entries({"b": 2.0}))
    for value in (1, 2):
        try:
            failing(value)
        except ValueError as error:
            print(error, repr(error), error.args)
    try:
        failing(True)
    except ValueError as error:
        print(error, repr(error))
    try:
        failing("x")
    except ValueError as error:
        print(error, repr(error))
    try:
        failing_two(2.0, "k")
    except KeyError as error:
        print(error, repr(error))
    print(through(True), through(4.0), nested(True), nested(5.0))


def calls_and_items() -> None:
    print(join([True, False], "-"), join([1.0, 2.5], "-"), join([1, 2], "-"))
    print(joined(["a", "b"]), joined([1.0]), joined([True]))
    print(as_texts([True]), as_texts([2.0]))
    print(mapped([1, 2], as_float), mapped([1, 3], above))
    print(logged("a", True), logged("b", 1.0), outer(2.0), outer(None))
    print(either(True, True), either(2.0, False), either(2.0, True))
    print(nestlist([[1.0], [2.0, 3.0]]), nestlist([[True]]))
    print(fun(as_float), fun(above), fun(listed))


def padding() -> None:
    print(padded(True), padded(2.0), padded("a"))


scalars_and_containers()
calls_and_items()
padding()
