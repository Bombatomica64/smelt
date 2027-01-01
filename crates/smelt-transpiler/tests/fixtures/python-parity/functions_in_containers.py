"""A function in a container is found by being the same one."""

from collections import Counter, OrderedDict, defaultdict, deque
from collections.abc import Callable


def one() -> int:
    return 1


def two() -> int:
    return 2


Make = Callable[[], int]


def as_keys() -> None:
    held: dict[Make | int, int] = {one: 1, 2: 3}
    print(held[one], held[2], two in held, held.get(two))
    held[two] = 5
    print(len(held), held.pop(one), one in held)
    steps: set[Make] = {one, two, one}
    steps.remove(one)
    print(len(steps), one in steps, two in steps)
    steps.discard(one)
    steps.add(one)
    print(len(steps))
    row: tuple[Make, ...] = (one, two, one)
    print(row.count(one), row.index(two), one in row)
    items: list[Make] = [one, two, one]
    print(items.count(one), items.index(two), two in items)
    items.remove(one)
    print(len(items), items == [two, one], items != [one, two])
    calls = Counter([one, two, one])
    print(calls[one], calls[two])
    by: defaultdict[Make, int] = defaultdict(int)
    by[one] += 2
    by[one] += 2
    print(by[one], by[two])
    names: dict[Make, str] = {one: "one"}
    print(names[one], two in names)


def as_items() -> None:
    row: list[Make] = [one]
    rows: list[list[Make]] = [row, [two]]
    print(row in rows, [] in rows, [one] in rows, rows.index([two]), rows.count([one]))
    pairs: list[tuple[str, Make]] = [("a", one), ("b", two)]
    print(("a", one) in pairs, ("a", two) in pairs, pairs.index(("b", two)))
    pairs.remove(("a", one))
    print(len(pairs), pairs == [("b", two)])
    table: dict[str, Make] = {"a": one}
    print(table == {"a": one}, table == {"a": two}, table in [{"a": one}])
    line: deque[Make] = deque([one, two])
    print(one in line, line.count(two), line.index(two), line == deque([one, two]))
    line.remove(one)
    print(len(line))
    maybe: list[Make | None] = [None, one]
    print(one in maybe, None in maybe, two in maybe, maybe.index(one))
    mixed: list[Make | str] = ["a", one]
    print(one in mixed, "a" in mixed, two in mixed)


def inside_others() -> None:
    by_number: dict[int, Make] = {1: one}
    print(by_number == {1: one}, by_number == {1: two}, by_number in [{1: one}])
    tuples: list[tuple[Make, ...]] = [(one,), (one, two)]
    print((one, two) in tuples, (two,) in tuples, tuples.index((one, two)))
    lines: list[deque[Make]] = [deque([one])]
    print(deque([one]) in lines, deque([two]) in lines)
    found: defaultdict[str, Make] = defaultdict(lambda: one)
    found["a"] = one
    other: defaultdict[str, Make] = defaultdict(lambda: one)
    other["a"] = two
    print(found == other, found == found)
    ordered: OrderedDict[str, Make] = OrderedDict([("a", one)])
    print(ordered == OrderedDict([("a", one)]), ordered == OrderedDict([("a", two)]))
    named: set[tuple[str, Make]] = {("a", one)}
    print(("a", one) in named, ("a", two) in named)
    named.remove(("a", one))
    print(len(named))
    chosen: set[Make] = {one}
    try:
        chosen.remove(two)
    except KeyError as error:
        print("no such function", str(error).startswith("<function"))
    try:
        print({one: 1}[two])
    except KeyError as error:
        print("no such key", str(error).startswith("<function"))
    maker: deque[Make] = deque([one])
    try:
        maker.remove(two)
    except ValueError as error:
        print(error)
    try:
        print((one, one).index(two))
    except ValueError as error:
        print(error)
    nested: list[list[Make | None]] = [[None, one]]
    print([None, one] in nested, [None, two] in nested)
    row: tuple[Make, int] = (one, 1)
    print(row == (one, 1), row == (two, 1), one in row, two in row)


as_keys()
as_items()
inside_others()
