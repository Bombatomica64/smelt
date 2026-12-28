from __future__ import annotations

from enum import Enum


class Outer:
    class Inner:
        count = 3

        def __init__(self, n: int) -> None:
            self.n = n

        @classmethod
        def of(cls, n: int) -> Outer.Inner:
            return cls(n + 1)

        @staticmethod
        def twice(n: int) -> int:
            return n * 2

    class Color(Enum):
        RED = "r"

    class Broken(Exception):
        pass


def fail() -> None:
    raise Outer.Broken("bad")
