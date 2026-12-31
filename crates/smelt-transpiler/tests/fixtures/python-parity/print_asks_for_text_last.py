"""`print` has all its arguments before it asks one for its text."""

import sys
from collections import Counter, OrderedDict, defaultdict, deque


class Counted:
    def __init__(self) -> None:
        self.count = 0

    def __str__(self) -> str:
        return f"count {self.count}"

    def more(self) -> int:
        self.count += 1
        return self.count


seen: deque[int] = deque()


class Entry:
    def __init__(self, size: int) -> None:
        self.size = size
        seen.append(size)


def main() -> None:
    counted = Counted()
    print(counted, counted.more(), counted, counted.more())
    print(counted, counted.count, counted.more(), counted.count)
    print(seen, Entry(4).size, seen)
    print(counted, counted.more(), sep="-")
    print(counted, counted.more(), file=sys.stdout)
    q: deque[int] = deque([1, 2])
    print(q, q.pop())
    print(f"{q} {q.pop()} {q}", q)
    o: OrderedDict[str, int] = OrderedDict([("a", 1), ("b", 2)])
    print(o, o.pop("a"))
    print([counted.count, counted.more()], counted)


def containers() -> None:
    xs: list[int] = [1, 2]
    print(xs, xs.pop())
    d: dict[str, int] = {"a": 1, "b": 2}
    print(d, d.pop("a"))
    q: deque[int] = deque([1, 2])
    print(q, q.pop())
    o: OrderedDict[str, int] = OrderedDict([("a", 1), ("b", 2)])
    print(o, o.pop("a"))
    c: Counter[str] = Counter("ab")
    print(c, c.pop("a"))
    e: defaultdict[str, int] = defaultdict(int, {"a": 1})
    print(e, e.pop("a"))
    text = f"{q} {q.pop()}"
    print(text)


def spread(xs: list[int]) -> None:
    q: deque[int] = deque([1, 2, 3])
    print(*xs, q, q.pop())
    print(q, q.pop(), sep="-", end="!\n")
    print(xs, xs.pop(), sep="-")
    print(xs, len(xs), xs.pop(), xs)


main()
containers()
spread([5, 6, 7])
