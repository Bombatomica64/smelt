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


def widened_and_raising(xs: list[int]) -> None:
    y: Any = xs
    y.append("q")
    y.extend([7, 5])
    try:
        xs.sort()
    except TypeError as error:
        print(error)
    print(xs)


def dynamic(y: Any) -> None:
    try:
        y.sort()
    except TypeError as error:
        print(error)
    print(y)
    try:
        y.sort(key=lambda v: (v,), reverse=True)
    except TypeError as error:
        print(error)
    print(y)


def items(numbers: list[int]) -> None:
    held = [Item(n) for n in numbers]
    try:
        held.sort()
    except ValueError as error:
        print(error)
    print(held)
    keyed = list(numbers)
    try:
        keyed.sort(key=Item)
    except ValueError as error:
        print(error)
    print(keyed)
    try:
        print(sorted(held))
    except ValueError as error:
        print(error, held)


def items_down(numbers: list[int]) -> None:
    held = [Item(n) for n in numbers]
    try:
        held.sort(reverse=True)
    except ValueError as error:
        print(error)
    print(held)
    keyed = list(numbers)
    try:
        keyed.sort(key=Item, reverse=True)
    except ValueError as error:
        print(error)
    print(keyed)
    try:
        print(sorted(held))
    except ValueError as error:
        print(error, held)


def bad_key(n: int) -> int:
    if n == 2:
        raise ValueError("no key")
    return -n


class Nosy:
    def __init__(self, n: int) -> None:
        self.n = n

    def __lt__(self, other: "Nosy") -> bool:
        lengths.append(len(shelf))
        if grows[0]:
            shelf.append(Nosy(99))
        return self.n < other.n

    def __repr__(self) -> str:
        return f"N{self.n}"


lengths: list[int] = []
grows = [False]
shelf: list[Nosy] = []


def as_any(value: Any) -> Any:
    return value


def widened() -> None:
    xs: list[int] = [3, 1, 2]
    y = as_any(xs)
    y.append("q")
    print(sorted(xs, reverse=True) if len(xs) == 9 else "short")
    try:
        print(sorted(xs))
    except TypeError as error:
        print(error)
    print(xs)
    y.remove("q")
    y.append(2.5)
    print(sorted(xs), sorted(xs, reverse=True))
    xs.sort()
    print(xs)
    y.remove(2.5)
    xs.sort(reverse=True)
    print(xs, sorted(xs))


def words() -> None:
    names: list[str] = ["b", "a"]
    held = as_any(names)
    held.append(4)
    try:
        names.sort(reverse=True)
    except TypeError as error:
        print(error)
    print(names)


widened_and_raising([3, 1, 2])
dynamic([3, 1, 2, "q", 0])
dynamic([5, 4, 3, "q", 9, 1])
items([4, 3, 9, 1, 13, 2, 0])
items_down([4, 3, 9, 1, 13, 2, 0])
long = [(n * 37) % 101 for n in range(150)]
items([n + 20 for n in long])
items([13 if at == 140 else n + 20 for at, n in enumerate(long)])
items_down([13 if at == 70 else n + 20 for at, n in enumerate(long)])
items([*range(20, 90), *range(50, 120), 13, 3])
xs = [3, 2, 1]
try:
    xs.sort(key=bad_key)
except ValueError as error:
    print(error, xs)
shelf.extend([Nosy(3), Nosy(1), Nosy(2)])
shelf.sort()
print(shelf, lengths)
grows[0] = True
try:
    shelf.sort(reverse=True)
except ValueError as error:
    print(error)
print(shelf)
widened()
words()
