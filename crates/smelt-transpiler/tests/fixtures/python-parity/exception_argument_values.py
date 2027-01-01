"""What a program reads of the arguments of an exception: each as the value it is."""

from collections import Counter, OrderedDict
from collections.abc import Generator
from dataclasses import dataclass


class Refused(Exception):
    def __init__(self, code: int, reason: str) -> None:
        super().__init__(code, reason)
        self.reason = reason


class Plain(ValueError):
    pass


@dataclass(frozen=True)
class Point:
    x: int


def raised(kind: int) -> Exception:
    try:
        if kind == 0:
            raise ValueError("bad", 3)
        if kind == 1:
            raise Refused(7, "late")
        if kind == 2:
            raise Plain(Point(1), [1, 2])
        if kind == 3:
            print({1: "a"}[5])
        if kind == 4:
            print([1][5])
        if kind == 5:
            print({"a": 1}["zz"])
        if kind == 6:
            int("x")
        if kind == 7:
            raise KeyError
    except Exception as error:
        return error
    return RuntimeError()


class Failed(Exception):
    pass


class Limit(Failed):
    def __init__(self, most: int) -> None:
        self.most = most
        super().__init__(f"at most {most}", most)

    def first(self) -> object:
        return self.args[0]


def steps(n: int) -> Generator[int, None, tuple[int, str] | None]:
    for i in range(n):
        yield i
    return (n, "end") if n else None


def delegate(n: int) -> Generator[int, None, str]:
    got = yield from steps(n)
    return repr(got)


def finish[T](made: Generator[int, None, T]) -> T:
    while True:
        try:
            next(made)
        except StopIteration as stop:
            return stop.value


def last[T](made: Generator[int, None, T]) -> list[T]:
    try:
        while True:
            next(made)
    except StopIteration as stop:
        return [stop.value]


print(last(steps(1)), last(delegate(0)))


def read_back() -> None:
    for kind in range(9):
        error = raised(kind)
        print(
            kind,
            len(error.args),
            error.args,
            [type(arg).__name__ for arg in error.args],
        )
        for arg in error.args:
            print("  ", arg, isinstance(arg, int))
    error = raised(0)
    make = raised(0)
    print(
        error.args in {error.args},
        error.args == make.args,
        error.args == ("bad", 3),
        "bad" in error.args,
    )
    text, code = error.args
    print(text.upper(), code + 1, error.args[-1] * 2, error.args[:1])
    number: int = error.args[1]
    print(number + 1, error.args and error.args[0], bool(RuntimeError().args))
    kept = raised(2).args
    point: Point = kept[0]
    print(kept[0] == Point(1), point.x, kept[1])


def kept_values() -> None:
    print(finish(steps(0)), finish(steps(2)), finish(delegate(1)))
    try:
        raise StopIteration
    except StopIteration as stop:
        print(stop.value, stop.value is None, stop.args)
    try:
        raise StopIteration(3, 4)
    except StopIteration as stop:
        print(stop.value + 1, stop.args)
    try:
        raise Limit(3)
    except Failed as problem:
        print(
            problem.args[1] + 1, f"{problem.args}", str(problem.args), len(problem.args)
        )
    limit = Limit(4)
    print(limit.first(), limit.args == (f"at most {limit.most}", 4))
    for made in (Counter("ab"), OrderedDict(a=1)):
        try:
            made.pop("zz")
        except KeyError as problem:
            print(problem.args[0] == "zz", problem.args)
    pairs = {(1, "a"): 2}
    try:
        print(pairs[(2, "b")])
    except KeyError as problem:
        key = problem.args[0]
        print(key, key == (2, "b"))
    try:
        {1.5}.remove(2.5)
    except KeyError as problem:
        print(problem.args[0] + 1)
    try:
        print(1 // 0)
    except ZeroDivisionError as problem:
        print(problem.args[0].upper())
    try:
        open("/nowhere/at/all")
    except OSError as problem:
        print(problem.args[0], problem.args[1], len(problem.args))
    try:
        raise SystemExit(4)
    except SystemExit as problem:
        print(problem.code, problem.args[0] + 1)


class Node:
    def __init__(self, name: str) -> None:
        self.name = name


def node() -> Generator[int, None, Node]:
    yield 1
    return Node("n")


def returned(made: Generator[int, None, Node]) -> Node:
    while True:
        try:
            next(made)
        except StopIteration as stop:
            return stop.value


print(returned(node()).name)
kept_values()
read_back()
