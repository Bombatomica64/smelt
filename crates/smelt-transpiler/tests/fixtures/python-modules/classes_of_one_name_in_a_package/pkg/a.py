from __future__ import annotations

from dataclasses import dataclass, field
from enum import Enum
from typing import Generic, NamedTuple, TypeVar

T = TypeVar("T", bound="Order")


@dataclass
class Order:
    ref: str
    parts: list[Order] = field(default_factory=list)

    class Note:
        def __init__(self, text: str) -> None:
            self.text = text

    def note(self) -> Order.Note:
        return Order.Note(self.ref)

    @classmethod
    def empty(cls) -> Order:
        return cls("none")

    @staticmethod
    def join(left: Order, right: Order) -> Order:
        return Order(left.ref + right.ref, [left, right])


class Pair(NamedTuple):
    left: int
    right: int


class Box(Generic[T]):
    def __init__(self, item: T) -> None:
        self.item = item

    def get(self) -> T:
        return self.item


class Mode(Enum):
    FAST = 1

    def next(self) -> Mode:
        return Mode.FAST


LIMIT = Order("limit")


def make(ref: str) -> Order:
    first = Order(ref)
    return Order(first.ref + "!")


def boxed(ref: str) -> Box[Order]:
    return Box(Order(ref))
