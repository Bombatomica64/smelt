from dataclasses import dataclass
from typing import Any, Callable, Iterator, Optional
def inc(x: int) -> int:
    return x + 1
def dec(x: int) -> int:
    return x - 1
@dataclass
class V:
    hooks: dict[str, Callable[[int], int]]
    n: int
@dataclass
class I:
    it: Iterator[int]
@dataclass
class L:
    fs: list[Callable[[int], int]]
@dataclass
class O:
    m: Optional[dict[str, Callable[[int], int]]]
@dataclass
class T:
    p: tuple[Callable[[int], int], int]
a = V({"i": inc}, 1)
x: Any = a
y: Any = V({"i": inc}, 1)
z: Any = V({"i": dec}, 1)
w: Any = V({"j": inc}, 1)
two: Any = V({"i": inc, "j": dec}, 1)
owt: Any = V({"j": dec, "i": inc}, 1)
print(x == x, x == a, x == y, x == z, x == w, two == owt, two == x)
def g2() -> Iterator[int]:
    yield 1
i = g2()
p: Any = I(i)
q: Any = I(i)
r: Any = I(g2())
print(p == p, p == q, p == r)
l1: Any = L([inc, dec])
l2: Any = L([inc, dec])
l3: Any = L([dec, inc])
print(l1 == l1, l1 == l2, l1 == l3)
o1: Any = O(None)
o2: Any = O({"a": inc})
o3: Any = O({"a": inc})
print(o1 == o1, o1 == o2, o2 == o3)
t1: Any = T((inc, 1))
t2: Any = T((inc, 1))
t3: Any = T((dec, 1))
print(t1 == t1, t1 == t2, t1 == t3)
print([x] == [y], x in [y], [x].index(y))
print(a == a, a == V({"i": inc}, 1), a == V({"i": dec}, 1))
