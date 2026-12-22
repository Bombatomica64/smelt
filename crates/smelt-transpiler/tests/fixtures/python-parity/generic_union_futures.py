"""A union with a type parameter, awaited from a generic coroutine."""

import asyncio
from typing import TypeVar

T = TypeVar("T")


async def later(value: T, count: int) -> list[T | int]:
    return [value, count]


async def one(value: T, count: int, pick: bool) -> T | int:
    if pick:
        return value
    return count


async def main() -> None:
    print(await later(2.5, 3), await later(3.0, 4), await later("s", 1))
    print(await one(2.5, 3, True), await one(3.0, 4, True), await one("s", 1, False))


asyncio.run(main())
