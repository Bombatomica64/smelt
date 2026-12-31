"""`==` and `is` of containers, of two classes and in a union."""

from collections import Counter, OrderedDict, defaultdict, deque
from collections.abc import KeysView

Items = (
    list[int]
    | tuple[int, ...]
    | set[int]
    | frozenset[int]
    | range
    | KeysView[int]
    | deque[int]
)
Mapped = dict[str, int] | OrderedDict[str, int] | Counter[str]


def numbers(n: int) -> list[int]:
    return [0, n]


def every() -> list[Items]:
    return [
        numbers(1),
        tuple(numbers(1)),
        set(numbers(1)),
        frozenset(numbers(1)),
        range(2),
        {0: 1, 1: 1}.keys(),
        deque(numbers(1)),
    ]


def items() -> None:
    held = every()
    for a in held:
        print(
            [a == b for b in every()],
            [a != b for b in every()],
            [a is b for b in every()],
            [a is b for b in held],
        )
        print(
            a == [0, 1],
            a == (0, 1),
            a == {0, 1},
            a == range(2),
            [0, 1] == a,
            range(2) == a,
            a == 3,
            a is a,
        )


def mappings() -> None:
    plain = {"a": 1}
    ordered = OrderedDict([("a", 1)])
    counts = Counter("a")
    filled: defaultdict[str, int] = defaultdict(int, {"a": 1})
    print(
        plain == ordered,
        ordered == plain,
        plain == counts,
        counts == plain,
        ordered == counts,
        counts != ordered,
    )
    print(
        plain == filled,
        filled != plain,
        filled == ordered,
        filled == counts,
        {"a": 2} == ordered,
    )
    held: list[Mapped] = [plain, ordered, counts, {"a": 2}]
    for m in held:
        print(
            [m == n for n in held],
            [m is n for n in held],
            m == {"a": 1},
            m != {"a": 2},
            m is plain,
        )


def optional(
    a: list[int] | None, b: list[int] | None, c: deque[int] | None, d: deque[int] | None
) -> None:
    print(a is b, a is a, c is d, c is c, a is None, c is not None, c == d)


def either(a: list[int] | set[int], b: list[int] | set[int], c: list[int]) -> None:
    print(a is b, a is a, a is c, c is a, a is not c, a is not b)


def stores(a: deque[int], b: deque[int], c: Counter[str], d: Counter[str]) -> None:
    ordered = OrderedDict([("a", 1)])
    print(
        a is b,
        a is a,
        c is d,
        c is c,
        a == b,
        c == d,
        ordered is OrderedDict(ordered),
        ordered is ordered,
    )


items()
mappings()
xs = [1]
queue = deque([1])
optional(xs, xs, queue, queue)
optional([1], [1], deque([1]), deque([1]))
optional(None, xs, None, queue)
optional(None, None, None, None)
either(xs, xs, xs)
either(xs, [1], xs)
either({1}, {1}, xs)
either({1}, xs, [1])
stores(queue, deque([1]), Counter("a"), Counter("a"))
