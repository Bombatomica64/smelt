import lib
from lib import total as add
from lib_unused import used


LIMIT = 100


class Holder:
    def __init__(self) -> None:
        self.v = "mine"


def label(n: str) -> str:
    return "main" + n


def total(xs: list[int]) -> int:
    return len(xs)


print(add((1, 2)), add({3}, scale=2), total([1]), label("x"), Holder().v)
print(lib.grow("ab"), lib.grow((1, 2)), lib.total([5], 1), LIMIT)


print(used((1, 2)))
