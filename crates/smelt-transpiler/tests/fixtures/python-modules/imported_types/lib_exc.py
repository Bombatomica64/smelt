from typing import NamedTuple


class Point(NamedTuple):
    x: int
    y: int


class Boom(Exception):
    def __init__(self, code: int) -> None:
        super().__init__(f"code {code}")
        self.code = code


class Soft(Boom):
    pass


def where() -> Point:
    return Point(3, 4)


def check(n: int) -> int:
    if n < 0:
        raise Soft(n)
    return n
