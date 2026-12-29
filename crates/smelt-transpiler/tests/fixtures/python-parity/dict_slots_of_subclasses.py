import collections
from collections import Counter, OrderedDict, defaultdict
from collections import OrderedDict as Ordered


def grouped(rows: list[tuple[str, int]]) -> dict[str, list[int]]:
    found: dict[str, list[int]] = defaultdict(list)
    for name, size in rows:
        found[name].append(size)
    return found


def losses() -> dict[int, tuple[int, int]]:
    found: dict[int, tuple[int, int]] = defaultdict(lambda: (0, 0))
    every, own = found[1]
    found[1] = (every + 1, own + True)
    return found


def again() -> dict[int, tuple[int, int]]:
    return losses()


def either(plain: bool) -> dict[str, int]:
    found: dict[str, int] = {}
    if not plain:
        found = {"b": 2}
    found["a"] = 1
    return found


class Book:
    def __init__(self) -> None:
        self.uses: dict[str, Counter[str]] = defaultdict(Counter)
        self.order: dict[str, int] = Ordered()
        self.sizes: dict[str, int] = {}
        self.count: dict[str, int] = collections.Counter()

    def add(self, name: str, kind: str) -> None:
        self.uses[kind][name] += 1
        self.order[name] = len(self.order)
        self.sizes[name] = 1
        self.count[name] += 2


def main() -> None:
    table = grouped([("a", 1), ("b", 2), ("a", 3)])
    table["c"].append(4)
    print(table, sorted(table), {name: sum(sizes) for name, sizes in table.items()})
    print(dict(again()), losses().get(2, (0, 0)), either(True), either(False))
    book = Book()
    book.add("x", "k")
    book.add("y", "k")
    book.add("x", "j")
    print(book.uses, book.order, book.sizes, book.count)
    print(sorted(book.uses, key=lambda kind: (-book.uses[kind].total(), kind)))
    nested: dict[str, dict[str, int]] = {"a": {"b": 1}}
    nested["a"]["b"] += 1
    nested["a"]["c"] = 5
    print(nested)


def mixed(flag: bool) -> dict[str, int]:
    found: dict[str, int] = defaultdict(int)
    if flag:
        return {"plain": 1}
    found["a"] += 1
    return {**found}


def rebound() -> None:
    found: dict[str, int] = defaultdict(int)
    found["a"] += 1
    found = defaultdict(lambda: 5)
    found["b"] += 1
    print(dict(found))


def keep(found: dict[str, int]) -> int:
    return len(found)


def shown() -> None:
    order: dict[str, int] = OrderedDict()
    order["a"] = 1
    order.update({"b": 2})
    print(order, "a" in order, list(order.items()), isinstance(order, dict))
    try:
        print(order["zz"])
    except KeyError as error:
        print("missing", error)


def classes() -> None:
    order: OrderedDict[str, int] = OrderedDict()
    print(isinstance(order, dict))
    print(isinstance(Counter("a"), dict), isinstance(Counter("a"), list))
    sizes: defaultdict[str, int] = defaultdict(int)
    print(isinstance(sizes, dict), isinstance(sizes, (dict, list)))


def slots() -> None:
    print(mixed(True), mixed(False), keep(mixed(False)))
    rebound()
    shown()
    classes()


main()
slots()
