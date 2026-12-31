"""A `range` in patterns, defaults, keys, loops and displays, past 64 bits too."""

import random
from dataclasses import dataclass, field
from typing import Any, Protocol


class Sized2(Protocol):
    def __len__(self) -> int: ...


@dataclass(frozen=True)
class Span:
    rows: range
    cols: range = range(2)
    extra: list[range] = field(default_factory=list)


def grown(n: int):
    xs = range(n)
    xs = list(xs)
    xs.append(9)
    return xs


def either(flag: bool) -> range | None:
    return range(3) if flag else None


def chosen(flag: bool, r: range) -> int:
    xs = r if flag else [7, 8]
    return len(xs) + sum(xs)


def first(r: range = range(4, 6)) -> int:
    return r[0]


def look(x: int | str | range) -> str:
    match x:
        case range():
            return f"range {len(x)}"
        case int():
            return "int"
        case _:
            return "str"


def main() -> None:
    print(
        grown(3),
        either(True),
        either(False),
        chosen(True, range(3)),
        chosen(False, range(3)),
        first(),
        first(range(9, 10)),
    )
    s = Span(range(3))
    print(
        s,
        s == Span(range(0, 3)),
        s.rows[-1],
        len(s.cols),
        isinstance(s.rows, (list, range)),
        isinstance(s.rows, list),
    )
    print(look(range(4)), look(3), look("a"))
    print(random.choice(range(5)) < 5)
    d = {range(3): "a", range(4): "b"}
    print(
        d[range(0, 3)], range(4) in d, range(9) in d, list(d), {range(1), range(0, 1)}
    )
    r = range(5)
    for i in r[1:]:
        if i == 3:
            break
        print(i, end=" ")
    print(
        [i * j for i in r for j in r if i < j][:5],
        {i: i for i in r},
        min(r),
        max(r, default=0),
        any(r),
        all(r),
    )
    a, b, c = range(3)
    print(a, b, c, r in [range(5)], [range(5)].index(r))
    big = range(10**20, 10**20 + 3)
    for n in big:
        print(n, end=" ")
    print(len(big), big[1], 10**20 + 5 in big, big.index(10**20 + 2))
    e = either(True)
    if e:
        print(e.start, e.step, "in" if 2 in e else "out")
    print(
        r.count(3),
        3 in range(5),
        -1 in range(5),
        sum(x for x in r),
        " ".join(str(x) for x in r),
    )
    print(r != [1], None in [r], r is not None, r == None)
    m = map(lambda x: x * 2, r)
    print(
        list(m),
        list(zip(r, "ab")),
        list(enumerate(range(2, 4))),
        dict(zip("ab", range(2))),
    )
    print(f"{r!r:>14}|{str(r):<14}|", "{}".format(r))
    t = tuple(range(3)) + (1,)
    xs = [0] * 3
    xs[0:2] = range(5)
    xs += range(2)
    xs.extend(range(1))
    print(t, xs, [*range(2), 5], (*range(2), 5))


main()
