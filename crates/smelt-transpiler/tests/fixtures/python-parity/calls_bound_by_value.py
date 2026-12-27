from typing import Callable, Awaitable
import asyncio
from functools import partial


def add(a: int, b: int = 10) -> int:
    return a * 100 + b


def total(first: int, *rest: int, scale: int = 1) -> int:
    return (first + sum(rest)) * scale


def one(a: int) -> int:
    return a + 1


class Box:
    def __init__(self, a: int, b: int = 5) -> None:
        self.a = a
        self.b = b

    def put(self, x: int, y: int = 7) -> int:
        return self.a + x * y


class Bare:
    pass


def call(f: Callable[[int, int], int], xs: list[int]) -> str:
    try:
        return str(f(*xs))
    except TypeError as e:
        return "TypeError " + str(e)


def make(f: Callable[[int], Box], xs: list[int]) -> str:
    try:
        b = f(*xs)
        return f"{b.a} {b.b}"
    except TypeError as e:
        return "TypeError " + str(e)


def bare(f: Callable[[], Bare], xs: list[int]) -> str:
    try:
        f(*xs)
        return "made"
    except TypeError as e:
        return "TypeError " + str(e)


def named(f: Callable[[int], int], xs: list[int], kw: dict[str, int], more: dict[str, int]) -> str:
    try:
        return str(f(*xs, **kw, **more))
    except TypeError as e:
        return "TypeError " + str(e)


plus = add
sets: list[list[int]] = [[1], [1, 2], [1, 2, 3], []]
for xs in sets:
    print(xs)
    print(call(add, xs))
    print(call(plus, xs))
    print(call(total, xs))
    print(call(lambda a, b: a - b, xs))
    print(call(lambda a, b=3: a - b, xs))
    print(call(lambda a, *r: a + sum(r), xs))
    print(call(lambda a, b, c=4: a + b + c, xs))
    print(call(Box(3).put, xs))
    print(named(partial(add, 4), xs, {}, {}))
    print(make(Box, xs))
    print(bare(Bare, xs), bare(lambda: Bare(), xs))


def outer(k: int) -> None:
    def inner(a: int, b: int = k) -> int:
        return a * k + b

    for xs in sets:
        print(call(inner, xs))
        g = inner
        print(call(g, xs))
        print(named(inner, xs, {}, {}), named(lambda v, w=k: v * w, xs, {}, {}))
    print(named(inner, [1], {"a": 2}, {"a": 3}))
    print(named(inner, [1], {"b": 2}, {}))


outer(9)

print(named(one, [1], {}, {}))
print(named(one, [], {"a": 4}, {}))
print(named(one, [1], {"a": 4}, {}))
print(named(one, [], {"a": 4}, {"a": 5}))
print(named(one, [], {"b": 4}, {}))
print(named(add, [], {"a": 4}, {"b": 5}))
print(named(total, [1], {"scale": 4}, {}))
print(named(Box(1).put, [], {"x": 1}, {"x": 2}))

handlers: list[Callable[[int, int], int]] = [add, lambda a, b: a * b]
for h in handlers:
    print(h(*[3, 4]), call(h, [1]))
table: dict[str, Callable[[int, int], int]] = {"add": add}
ys = [5, 6]
print(table["add"](*ys))


class Bus:
    def __init__(self, handler: Callable[[int, int], int]) -> None:
        self.handler = handler

    def fire(self, xs: list[int]) -> int:
        return self.handler(*xs)


print(Bus(add).fire([1]), Bus(add).fire([1, 2]))
