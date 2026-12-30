from enum import StrEnum


class Color(StrEnum):
    RED = "red"


def one(s: str) -> None:
    print(sorted([s, "a"]))


def two(s: str) -> None:
    print([s, "a"])


def three(s: str) -> None:
    found = sorted([s, "a"])
    print(found)


def four(s: str) -> None:
    print(list(reversed([s, "a"])), {s: 1}, (s, 1))


one(Color.RED)
two(Color.RED)
three(Color.RED)
four(Color.RED)


class Shelf:
    def __init__(self, first: str) -> None:
        self.names = [first]

    def put(self, name: str) -> None:
        self.names.append(name)


def five(s: str, n: float) -> None:
    held: dict[str, float] = {}
    held[s] = n
    print(held, f"{[s]}", s, [s.upper()], [s + "!"], {"k": [s]})


shelf = Shelf(Color.RED)
shelf.put(Color.RED)
print(shelf.names)
five(Color.RED, 2.5)
