# A tuple of any length, stored: in an attribute, a default, a container, a union.
from typing import Iterator
from dataclasses import dataclass, field


class A:
    kind: tuple[str, ...] = ("a", "b")

    def __init__(self, *dims: int) -> None:
        self.dims = dims
        self.extra: tuple[int, ...] = ()
        self.maybe: tuple[int, ...] | None = None

    def grow(self, n: int) -> None:
        self.dims += (n,)
        self.extra = self.extra + (n, n)
        self.maybe = self.dims
        x, self.extra = 1, self.dims[1:]
        print(x, self.extra)


a = A(1, 2)
a.grow(3)
print(a.dims, a.extra, a.maybe, A.kind, a.kind[0])
if a.maybe is not None:
    print(a.maybe[0], len(a.maybe))


@dataclass
class D:
    xs: tuple[int, ...]
    ys: tuple[str, ...] = ()
    zs: list[tuple[int, ...]] = field(default_factory=list)


d = D((1, 2))
d.ys = ("q",)
d.zs.append(d.xs)
print(d, d == D((1, 2), ("q",), [(1, 2)]))


@dataclass(frozen=True)
class F:
    xs: tuple[int, ...]


print(hash(F((1, 2))) == hash(F((1, 2))), {F((1,)): 1}[F((1,))])
t: tuple[int, ...] = ()
for i in range(3):
    t = t + (i,)
t += (9,)
print(t)


def loop(*xs: int) -> tuple[int, ...]:
    while len(xs) > 1:
        xs = xs[1:]
    return xs


print(loop(1, 2, 3))
g: tuple[int, ...] = (1,)


def setg(*v: int) -> None:
    global g
    g = v


setg(4, 5)
print(g)
ls: list[tuple[int, ...]] = [(1,), (2, 3)]
ls[0] = (7, 8, 9)
ls[1] += (4,)
print(ls, sorted(ls), max(ls))
dd: dict[str, tuple[int, ...]] = {}
dd["a"] = (1,)
dd["b"] = t
print(dd, dd["b"][-1])
dd.setdefault("c", ())
print(dd.get("c"), dd.get("z"))

print([len(q) for q in ls], {q[0]: q for q in ls})


def opt(x: tuple[int, ...] | int) -> int:
    return x if isinstance(x, int) else sum(x)


print(opt(3), opt((1, 2, 3)))
u = t if len(t) > 9 else (1, 2)
print(u)


def yy(*a: str) -> Iterator[str]:
    yield from a


print(list(yy("m", "n")))
print("%s %s" % ("a", 1), t == [0, 1, 2, 9], t.count(9), t.index(9), t * 2, 3 in t)
import copy, json

print(json.dumps({"a": t}), tuple(reversed(t)), tuple(str(i) for i in t))
assert t, "no"
del dd["a"]
print(dd)
ll = [1]
ll += (2, 3)
ll += t
print(ll)
ts: set[tuple[int, ...]] = {(1,), (1, 2), (1,)}
ts.add(t)
print(len(ts), t in ts, (5,) in ts)
