from enum import Enum
from typing import NamedTuple


class Order:
    def __init__(self, number: int) -> None:
        self.number = number


class Late(Exception):
    pass


Purchase = Order
Failure = Late
Count = int


class Place(NamedTuple):
    row: int
    seat: int


class Color(Enum):
    RED = "r"


Seat = Place
Shade = Color
Refused = ValueError


def newest(orders: list[Purchase]) -> Purchase:
    return max(orders, key=lambda order: order.number)
