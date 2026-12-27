from typing import Awaitable, Callable, TypeVar
import asyncio

T = TypeVar("T")
U = TypeVar("U")


async def later(a: int, b: int = 2) -> int:
    return a + b


async def run(f: Callable[[int, int], Awaitable[int]], xs: list[int]) -> str:
    try:
        return str(await f(*xs))
    except TypeError as e:
        return "TypeError " + str(e)


async def main() -> None:
    print(await run(later, [1]))
    print(await run(later, [1, 5]))
    print(await run(later, []))


asyncio.run(main())


def apply(f: Callable[[T], U], xs: list[T]) -> U:
    return f(*xs)


def text(n: int, tail: str = "!") -> str:
    return str(n) + tail


def pick(items: list[int], at: int = 0) -> int:
    items.append(at)
    return items[at]


print(apply(text, [4]))
print(apply(lambda n: n * 2, [4]))
print(apply(lambda s: s.upper(), ["ab"]))


def ratio(a: float, b: float = 2.0) -> float:
    return a / b


def half(f: Callable[[float], float], xs: list[float]) -> float:
    return f(*xs)


print(half(ratio, [3.0]), half(ratio, [3.0, 4.0]))


def grow(f: Callable[[list[int]], int], xs: list[list[int]]) -> int:
    return f(*xs)


mine = [7, 8]
print(grow(pick, [mine]), mine)


def order(name: str) -> int:
    print("arg", name)
    return len(name)


def chosen() -> Callable[[int, int], int]:
    print("callee")
    return lambda a, b=order("default"): a * 10 + b


rest = [1]
print(chosen()(*rest))
print(chosen()(order("x"), *rest))


def size(f: Callable[[str], int], xs: list[str]) -> str:
    try:
        return str(f(*xs))
    except TypeError:
        return "TypeError"


print(size(len, ["abc"]), size(len, []), size(int, ["12"]))


def wrap(f: Callable[[int], int]) -> Callable[[int], int]:
    def inner(*args: int) -> int:
        return f(*args)

    return inner


@wrap
def twice(n: int) -> int:
    return n * 2


print(twice(4))
