from dataclasses import dataclass
from enum import Enum
from typing import Protocol, TypedDict


class Order:
    def __init__(self, ref: str) -> None:
        self.ref = ref

    def label(self) -> str:
        return f"shop {self.ref}"


@dataclass
class Line:
    sku: str
    order: "Order"


class Status(Enum):
    OPEN = "open"
    PAID = "paid"


class RefusedError(Exception):
    pass


class Priced(Protocol):
    def price(self) -> int: ...


class Row(TypedDict):
    name: str
    count: int


class _Cache:
    def __init__(self) -> None:
        self.hits = 0

    def hit(self) -> int:
        self.hits += 1
        return self.hits


_cache = _Cache()


def hit() -> int:
    return _cache.hit()


def refuse(why: str) -> None:
    raise RefusedError(why)


def cost(item: Priced) -> int:
    return item.price() * 2


def row(name: str) -> Row:
    return {"name": name, "count": 1}


def make(ref: str) -> Order:
    return Order(ref)
