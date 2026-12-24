"""Keyword arguments reach the parameter they name, however a method is called."""

import asyncio
from dataclasses import dataclass
from typing import Protocol


class Counter:
    def __init__(self, start: int = 0, step: int = 1) -> None:
        self.start = start
        self.step = step

    def show(self, first: int = 0, second: int = 5) -> str:
        return f"{first} {second} from {self.start} by {self.step}"

    def both(self) -> str:
        return self.show(second=8)

    def named_only(self, first: int, *, second: int = 5) -> str:
        return f"{first} {second}"

    @classmethod
    def made(cls, step: int = 1, start: int = 0) -> "Counter":
        return cls(step=step, start=start)

    @staticmethod
    def joined(left: str, right: str = "right", mark: str = "-") -> str:
        return left + mark + right

    async def later(self, first: int = 0, second: int = 5) -> int:
        return first * 10 + second


class Louder(Counter):
    def __init__(self, start: int) -> None:
        super().__init__(step=3, start=start)

    def show(self, first: int = 0, second: int = 5) -> str:
        return super().show(second=first, first=second).upper()


class Plain(Counter):
    pass


class Tally:
    def show(self, first: int = 0, second: int = 6) -> str:
        return f"tally {first} {second}"


class Shown(Protocol):
    def show(self, first: int = 0, second: int = 5) -> str: ...


@dataclass
class Size:
    width: int
    height: int = 1

    def scaled(self, by: int = 1, add: int = 0) -> int:
        return self.width * self.height * by + add


def through_union(shown: Counter | Tally) -> str:
    return shown.show(second=2) + ", " + shown.show(1) + ", " + shown.show()


def through_protocol(shown: Shown) -> str:
    return ", ".join([shown.show(1, second=9), shown.show(second=2), shown.show(1), shown.show()])


counter = Counter(step=2)
print(counter.show(1, second=2))
print(counter.show(first=7))
print(counter.show(second=4, first=3))
print(counter.both(), counter.named_only(1, second=2))
print(Counter.made(start=4).show(), Counter.made(3, start=1).show())
print(Counter.joined("left", mark="+"), counter.joined(right="r", left="l"))
print(Counter.show(counter, second=1))
print(asyncio.run(counter.later(second=1)))
print(Louder(start=9).show(first=1))
print(Plain(step=6).show(second=0))
print(through_union(counter), through_union(Tally()))
print(through_protocol(counter), through_protocol(Tally()))
print(Size(height=2, width=3).scaled(add=1), Size(4).scaled(add=1, by=2))
