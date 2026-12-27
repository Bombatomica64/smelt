from dataclasses import dataclass
from typing import Any, Callable


@dataclass
class H:
    f: Callable[[int], int]


@dataclass(frozen=True)
class F:
    f: Callable[[int], int]


def inc(x: int) -> int:
    return x + 1


def same(x: Any, y: Any) -> None:
    print("same", x == y)


h = H(inc)
same(h, h)
same(h, 1)
same(F(inc), 1)
print(h.f(2))


@dataclass
class G:
    n: int
    f: Callable[[int], int] | None
    fs: list[Callable[[int], int]]


def dec(x: int) -> int:
    return x - 1


same(H(inc), H(inc))
same(H(inc), H(dec))
same(F(inc), F(inc))
same(G(1, None, [inc]), G(1, None, [inc]))
same(G(1, inc, [inc]), G(1, inc, [dec]))
same(G(1, inc, [inc]), G(2, inc, [inc]))
