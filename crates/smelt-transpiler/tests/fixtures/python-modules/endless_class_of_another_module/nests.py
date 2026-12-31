from __future__ import annotations

from typing import Generic, Optional, TypeVar

T = TypeVar("T")


class Nest(Generic[T]):
    def __init__(self, value: T, under: Optional[Nest[list[T]]] = None) -> None:
        self.value = value
        self.under = under

    @staticmethod
    def of(value: T) -> Nest[T]:
        return Nest(value)
