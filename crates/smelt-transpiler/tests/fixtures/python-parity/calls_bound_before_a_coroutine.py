import asyncio
from typing import Awaitable, Callable, Iterator


async def later(a: int, b: int = 2) -> int:
    return a + b


def steps(n: int, by: int = 1) -> Iterator[int]:
    for i in range(0, n, by):
        yield i


async def run(f: Callable[[int], Awaitable[int]], xs: list[int]) -> None:
    try:
        waiting = f(*xs)
    except TypeError as e:
        print("at the call", e)
        return
    print("made")
    print(await waiting)


def walk(f: Callable[[int], Iterator[int]], xs: list[int]) -> None:
    try:
        made = f(*xs)
    except TypeError as e:
        print("at the call", e)
        return
    print("made")
    print(list(made))


async def main() -> None:
    async def inner(a: int, b: int = 5) -> int:
        return a * b

    for xs in [[1], [1, 5], [1, 2, 3]]:
        await run(later, xs)
        await run(inner, xs)


asyncio.run(main())
for xs in [[3], [6, 2], [1, 2, 3]]:
    walk(steps, xs)
