"""Functions given where a class, a union or a type variable with constraints says their type."""

from collections.abc import Callable
from typing import TypeVar

N = TypeVar("N", int, float)


def twice(n: N) -> N:
    return n + n


def call[**P, R](f: Callable[P, R], *args: P.args, **kwargs: P.kwargs) -> R:
    return f(*args, **kwargs)


def apply[T](f: Callable[[T], T], v: T) -> T:
    return f(v)


print(apply(twice, 3), apply(twice, 1.5))
print(call(twice, 3), call(twice, n=2.5))


class Step:
    def __init__(self, run: Callable[[int], int]) -> None:
        self.run = run


print(Step(lambda n: n + 1).run(2), Step(twice).run(4))


def odd(n: int) -> bool:
    return n % 2 == 1


def kept[T](test: str | Callable[[T], bool], value: T) -> bool:
    if isinstance(test, str):
        return test == "all"
    return test(value)


class Rule[T]:
    def __init__(self, name: str, test: str | Callable[[T], bool]) -> None:
        self.name = name
        self.test = test

    def says(self, value: T) -> bool:
        test = self.test
        if isinstance(test, str):
            return test == "all"
        return test(value)


print(kept(odd, 3), kept("all", 2), kept(odd, 2))
rule = Rule("odd", odd)
print(rule.says(3), rule.says(4))
print(Rule[int]("many", lambda n: n > 5).says(6))
every: Rule[str] = Rule("every", "all")
print(every.says("x"))


class Source[T]:
    def __init__(self, items: list[T] | Callable[[], list[T]]) -> None:
        self.items = items

    def first(self) -> T:
        items = self.items
        return items[0] if isinstance(items, list) else items()[0]


print(Source([4, 5]).first() + 1, Source(lambda: ["a"]).first().upper(), Source([str(1)]).first().zfill(3))


def same[T](step: Callable[[T], T]) -> Callable[[T], T]:
    return step


def after(number: int) -> int:
    return number + 1


def adder(by: int) -> Callable[[int], Callable[[int], int]]:
    return lambda first: lambda second: by + first + second


def chosen() -> Callable[[Callable[[int], int] | None], int | str]:
    return lambda step: "none" if step is None else step(1)


following = same(after)
choosing = chosen()
adding = adder(100)


def used(number: int) -> int:
    print(choosing(None), choosing(after))
    return following(number) + adding(10)(number)


print(used(3), following(4), adding(1)(2))
