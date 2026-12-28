from typing import Any


class Item:
    def __init__(self, n: int) -> None:
        self.n = n

    def __lt__(self, other: "Item") -> bool:
        if other.n == 13 or self.n == 13:
            raise ValueError("unlucky")
        return self.n < other.n

    def __repr__(self) -> str:
        return str(self.n)


class Shelf:
    def __init__(self, items: list[Item]) -> None:
        self.items = items
        self.by_name: dict[str, list[Item]] = {"a": items[:]}


shelf = Shelf([Item(3), Item(2), Item(1), Item(13), Item(0)])
rows: list[list[Item]] = [[Item(5), Item(4), Item(13)]]
pair: tuple[list[Item], int] = (rows[0], 1)
mixed: list[int] = [3, 1]
wide: Any = mixed
wide.append("x")
wide.append(0)


def attempt(which: int) -> None:
    if which == 0:
        shelf.items.sort()
    elif which == 1:
        shelf.by_name["a"].sort(reverse=True)
    elif which == 2:
        rows[0].sort()
    elif which == 3:
        mixed.sort()
    else:
        pair[0].sort(key=lambda item: item)


for which in range(5):
    try:
        attempt(which)
    except (ValueError, TypeError) as error:
        print(which, error)
    print(shelf.items, shelf.by_name, rows, mixed)
