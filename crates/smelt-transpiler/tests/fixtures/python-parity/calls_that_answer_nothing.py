import asyncio
from collections.abc import Callable
from dataclasses import dataclass
from typing import Protocol


def noisy(tag: str) -> None:
    print("noisy", tag)


async def later(tag: str) -> None:
    await asyncio.sleep(0)
    print("later", tag)


def returned() -> int | None:
    return noisy("returned")


async def awaited() -> int | None:
    return await later("awaited")


def takes(value: int | None, other: str | None = None) -> None:
    print(value, other)


def calls(back: Callable[[int], int | None]) -> None:
    print(back(3))


class Port(Protocol):
    def flag(self, n: int) -> bool | None: ...
    def either(self, n: int) -> int | str | None: ...
    def whole(self, n: int) -> object: ...


class Silent:
    def flag(self, n: int) -> None:
        print("flag", n)

    def either(self, n: int) -> None:
        print("either", n)

    def whole(self, n: int) -> None:
        print("whole", n)


def ask(port: Port) -> None:
    print(port.flag(1), port.either(2), port.whole(3))


@dataclass
class Held:
    a: int | None


held: int | None = noisy("held")
print(held, returned())
takes(noisy("first"), noisy("second"))
takes(1, other=noisy("named"))
calls(lambda n: noisy(f"lambda {n}"))
print(Held(noisy("field")).a)
items: list[int | None] = [1, noisy("item"), 2]
print(len(items), items[1])
items.append(noisy("appended"))
print(items)
chosen: int | None = noisy("chosen") if len(items) > 2 else 1
print(chosen)
stored: int | None = 1
stored = noisy("stored")
print(stored)


ask(Silent())


async def fails() -> None:
    await asyncio.sleep(0)
    raise ValueError("lost")


async def through() -> int | None:
    return await fails()


async def main() -> None:
    try:
        await through()
    except ValueError as e:
        print("caught", e)
    print(await awaited())
    takes(await later("argument"))
    kept: int | None = await later("kept")
    print(kept)


asyncio.run(main())
