from collections import deque
from collections.abc import Callable
from typing import Any


def walk(a: Any, step: Callable[[int], object]) -> None:
    seen: list[int] = []
    try:
        for item in a:
            seen.append(item)
            step(item)
    except RuntimeError as error:
        print("RuntimeError", error)
    print(seen, a)


def changes(make: Callable[[], Any]) -> None:
    a = make()
    walk(a, lambda item: a.append(9) if item == 1 else None)
    b = make()
    walk(b, lambda item: b.append(b.popleft()))
    c = make()
    walk(c, lambda item: c.reverse())
    d = make()
    walk(d, lambda item: d.rotate(3))
    e = make()
    walk(e, lambda item: e.insert(0, 5) if item == 3 else None)
    f = make()
    walk(f, lambda item: f.remove(2) if item == 2 else None)
    g = make()
    walk(g, lambda item: g.clear())
    h = make()
    walk(h, lambda item: h.extend([]))


def items(a: Any) -> None:
    for item in a:
        a[0] = 7
        del a[-1]
        print(item)


def total(a: Any) -> None:
    print(sum(item for item in a), [item + 1 for item in a], list(a), 2 in a)
    first, *rest = a
    print(first, rest)


changes(lambda: deque([1, 2, 3]))
total(deque([1, 2, 3]))
try:
    items(deque([1, 2, 3]))
except RuntimeError as error:
    print("RuntimeError", error)
