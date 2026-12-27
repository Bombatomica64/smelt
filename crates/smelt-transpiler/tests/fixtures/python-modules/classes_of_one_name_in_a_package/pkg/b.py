from dataclasses import dataclass
from enum import Enum
from typing import NamedTuple

from . import a
from .a import Order as Base


@dataclass
class Order(Base):
    size: int = 0

    def total(self) -> int:
        return self.size + len(self.parts)


class Pair(NamedTuple):
    left: str
    right: str


class Mode(Enum):
    FAST = "fast"
    SLOW = "slow"


class _Hidden:
    def show(self) -> str:
        return "b"


def hidden() -> str:
    return _Hidden().show()


def wrap(order: a.Order) -> Order:
    return Order(order.ref, [order], 5)
