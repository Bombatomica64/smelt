from dataclasses import dataclass
from enum import Enum
from typing import Protocol, TypedDict

from shop import Order as ShopOrder


class Order(ShopOrder):
    def __init__(self, ref: str, bin: int) -> None:
        super().__init__(ref)
        self.bin = bin

    def label(self) -> str:
        return f"stock {self.bin} " + super().label()


@dataclass
class Line:
    bin: int
    parts: list[int]


class Status(Enum):
    FULL = 1
    EMPTY = 2


class RefusedError(Exception):
    pass


class Priced(Protocol):
    def price(self) -> int: ...

    def weight(self) -> int: ...


class Row(TypedDict):
    bin: int


class _Cache:
    def __init__(self) -> None:
        self.misses = 10

    def miss(self) -> int:
        self.misses -= 1
        return self.misses


_cache = _Cache()


def miss() -> int:
    return _cache.miss()


def refuse(why: str) -> None:
    raise RefusedError(why)


def burden(item: Priced) -> int:
    return item.price() + item.weight()


def row(bin: int) -> Row:
    return {"bin": bin}
