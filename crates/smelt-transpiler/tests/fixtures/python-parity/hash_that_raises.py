from dataclasses import dataclass


class Bad:
    def __eq__(self, other: object) -> bool:
        return True


class Picky:
    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        if isinstance(other, Picky) and self.n != other.n:
            raise ValueError("different")
        return True

    def __hash__(self) -> int:
        if self.n < 0:
            raise ValueError("negative")
        return 1


@dataclass(unsafe_hash=True)
class Loose:
    a: int
    b: str


def add(items: set[Picky], n: int) -> int:
    items.add(Picky(n))
    return len(items)


def put(items: dict[Picky, int], n: int) -> int:
    items[Picky(n)] = n
    return len(items)


picked: set[Picky] = set()
table: dict[Picky, int] = {}
for n in [1, 1, 2, -1]:
    try:
        print(add(picked, n))
    except ValueError as error:
        print("set", error)
    try:
        print(put(table, n))
    except ValueError as error:
        print("dict", error)
    try:
        table[Picky(n)] = 5
        print("ok", table[Picky(n)], Picky(n) in picked)
    except ValueError as error:
        print("inline", error)
print(len({Loose(1, "a"), Loose(1, "a"), Loose(2, "a")}))
