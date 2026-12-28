from __future__ import annotations


class Money:
    def __init__(self, cents: int) -> None:
        self.cents = cents

    def __add__(self, other: object) -> Money:
        if not isinstance(other, Money):
            return NotImplemented
        return Money(self.cents + other.cents)

    def __lt__(self, other: object) -> bool:
        if not isinstance(other, Money):
            return NotImplemented
        return self.cents < other.cents

    def __repr__(self) -> str:
        return f"{self.cents}c"

    __str__ = __repr__


class Tax(Money):
    def __radd__(self, other: Money) -> Money:
        return Money(other.cents * 2)
