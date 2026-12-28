from collections import Counter, OrderedDict, defaultdict, deque
from collections.abc import Generator
from enum import IntEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 2


def held(xs: set[int]) -> list[str]:
    return [type(x).__name__ for x in sorted(xs)]


def in_deque(xs: deque[int]) -> list[str]:
    return [type(x).__name__ for x in xs]


def in_counter(xs: Counter[int]) -> list[str]:
    return [type(x).__name__ for x in xs]


def in_ordered(xs: OrderedDict[int, str]) -> list[str]:
    return [type(x).__name__ for x in xs]


def in_default(xs: defaultdict[str, int]) -> list[str]:
    return [type(x).__name__ for x in xs.values()]


def counted(n: int) -> Generator[int, None, int]:
    yield n
    return Level.HIGH


def main() -> None:
    a: set[int] = {Level.LOW, 5}
    b: set[int] = {5, 6}
    print(
        held(a),
        held(a | b),
        held(a & b),
        held(a - b),
        held(a.union(b)),
        held(b.union({7})),
        a.isdisjoint({9}),
        a.issubset({1, 5, 6}),
        a <= b,
    )
    a.update({8})
    a |= {9}
    print(sorted(a), held(a), {1, 5} == a)
    q: deque[int] = deque([1, 2])
    q.append(Level.HIGH)
    q.appendleft(3)
    print(in_deque(q), q)
    print(2 in q, q.popleft() + 1, max(q))
    c: Counter[int] = Counter([1, 1, 3])
    c[Level.HIGH] += 1
    print(in_counter(c), c, c[2], c.most_common(1), sum(c.values()))
    o: OrderedDict[int, str] = OrderedDict([(1, "a")])
    o[Level.HIGH] = "b"
    print(in_ordered(o), o, o[2], o.get(1), [k for k in o])
    d: defaultdict[str, int] = defaultdict(int)
    d["a"] += 1
    d["b"] = Level.LOW
    d["b"] += 1
    d["c"] = Level.HIGH
    print(in_default(d), d["a"], d["zz"], d["c"] + 1)
    g = counted(Level.LOW)
    print(type(next(g)).__name__)
    xs: list[int] = [1, 2]
    xs.extend([3])
    xs += [4]
    xs.insert(0, Level.HIGH)
    xs[1] = Level.LOW
    xs[2:3] = [7, 8]
    ys = xs + [5]
    zs = xs[:2]
    print(
        [type(x).__name__ for x in xs],
        ys,
        zs,
        xs * 2,
        [*xs, 1],
        xs == [2, 1, 7, 8, 3, 4],
        xs.count(2),
        list(reversed(xs)),
        sum(xs),
        [x + 1 for x in xs if x > 1],
        {x: x for x in xs},
        any(xs),
        all(xs),
        list(zip(xs, ys)),
        list(enumerate(xs)),
        sorted(xs, key=lambda x: -x),
        sorted(xs, reverse=True),
    )
    m: dict[str, int] = {"a": Level.LOW, "b": 3}
    m.update({"c": 4})
    m |= {"d": 5}
    print(
        {k: type(v).__name__ for k, v in m.items()},
        m.setdefault("e", 6),
        m.pop("a") + 1,
        m.get("zz", 0),
        max(m.values()),
        sorted(m.items(), key=lambda kv: kv[1]),
        min(m, key=lambda k: m[k]),
        {**m, "f": 1},
        sum(m.values()),
        m == {"b": 3, "c": 4, "d": 5, "e": 6},
    )


main()
