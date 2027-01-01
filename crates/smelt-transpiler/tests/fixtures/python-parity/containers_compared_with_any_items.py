from typing import Any


class Row:
    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Row) and self.n == other.n


def same(xs: list[Any], ys: list[str]) -> bool:
    return xs == ys


def held(x: list[Any] | list[str] | int, y: list[Any] | list[str] | int) -> bool:
    return x == y


def maps(x: dict[str, Any], y: dict[str, int]) -> bool:
    return x == y


def pairs(x: tuple[Any, int], y: tuple[float, int]) -> bool:
    return x == y


def rows(x: list[Any], y: list[Row]) -> bool:
    return x == y


a: list[Any] = ["a"]
n: list[Any] = [1]
r = Row(1)
rs: list[Any] = [Row(1)]
print(same(a, ["a"]), same(n, ["a"]), same([], []))
print(held(a, ["a"]), held(["a"], a), held(n, 1), held(n, ["a"]), held(1, 1))
print(maps({"a": 1}, {"a": 1}), maps({"a": 1.0}, {"a": 1}), maps({"a": "1"}, {"a": 1}))
nan = float("nan")
print(pairs((1, 2), (1.0, 2)), pairs((nan, 1), (nan, 1)), pairs(("a", 1), (1.0, 1)))
print(rows(rs, [r]), rows(rs, [Row(2)]))
