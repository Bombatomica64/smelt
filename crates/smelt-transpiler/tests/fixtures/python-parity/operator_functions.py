import operator
from collections.abc import Callable
from dataclasses import dataclass
from functools import reduce
from itertools import accumulate, groupby
from operator import attrgetter, itemgetter, methodcaller


@dataclass
class Point:
    x: int
    y: int


@dataclass
class Item:
    name: str
    at: Point

    def shifted(self, by: int, *, up: int = 0) -> int:
        return self.at.x + by + up


def column() -> int:
    print("asked once")
    return 1


BY_NAME = attrgetter("name")


def main() -> None:
    rows: list[tuple[str, int]] = [("b", 2), ("a", 3), ("c", 1)]
    print(
        sorted(rows, key=itemgetter(1)),
        max(rows, key=itemgetter(1)),
        min(rows, key=operator.itemgetter(-1)),
    )
    print(sorted(rows, key=itemgetter(1, 0), reverse=True))
    print(list(map(itemgetter(0), rows)), [itemgetter(1)(row) for row in rows])
    items = [Item("z", Point(1, 2)), Item("k", Point(0, 5)), Item("m", Point(3, 0))]
    print([item.name for item in sorted(items, key=attrgetter("name"))])
    print([item.name for item in sorted(items, key=attrgetter("at.x", "name"))])
    print([item.name for item in sorted(items, key=methodcaller("shifted", -2, up=1))])
    print(
        list(map(methodcaller("upper"), ["a", "b"])), methodcaller("split", ",")("a,b")
    )
    print(
        reduce(operator.add, [1, 2, 3]),
        reduce(operator.mul, [2, 3, 4], 1),
        operator.sub(5, 3),
    )
    print(
        list(accumulate([1, 2, 3], operator.mul)),
        list(map(operator.add, [1, 2], [3, 4])),
    )
    print(
        operator.contains([1, 2], 2),
        operator.not_(0),
        operator.truth("a"),
        operator.neg(4),
        operator.eq("a", "b"),
    )
    lists: list[list[int]] = [[1, 9], [2, 3]]
    print(sorted(lists, key=itemgetter(column())))
    records: list[dict[str, int]] = [{"n": 3}, {"n": 1}]
    records.sort(key=itemgetter("n"))
    print(records)
    second = itemgetter(1)
    print(second(rows[0]), sorted(rows, key=second))
    for key, group in groupby(sorted(rows, key=itemgetter(1)), key=itemgetter(1)):
        print(key, list(group))
    ops: dict[str, Callable[[int, int], int]] = {"+": operator.add, "-": operator.sub}
    print(ops["+"](4, 2), ops["-"](4, 2))
    print([item.name for item in sorted(items, key=BY_NAME)])


main()
