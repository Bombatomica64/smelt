from collections import defaultdict, deque
from collections.abc import Generator
from dataclasses import dataclass
from typing import Callable, Protocol, TypeVar


# alias named
TAliasNamed = TypeVar("TAliasNamed")
Pred = Callable[[TAliasNamed], bool]


def keep(xs: list[TAliasNamed], f: Pred[TAliasNamed]) -> list[TAliasNamed]:
    return [x for x in xs if f(x)]


def big_alias_named(n: int) -> bool:
    return n > 1


print(keep([1, 2, 3], big_alias_named))


# alias695 cb
type Step[A, B] = Callable[[A], B]


def ap_alias695_cb[T, U](v: T, f: Step[T, U]) -> U:
    return f(v)


def big_alias695_cb(n: int) -> str:
    return str(n)


print(ap_alias695_cb(1, big_alias695_cb), ap_alias695_cb("a", lambda s: s + "b"))


# alias695 pair
type Pair[A] = tuple[A, A]


def both_alias695_pair[T](p: Pair[T]) -> list[T]:
    return [p[0], p[1]]


print(both_alias695_pair((1, 2)), both_alias695_pair(("a", "b")))


# alias swap
type Sw[A, B] = tuple[B, A]


def sw[A, B](p: Sw[A, B]) -> Sw[B, A]:
    return (p[1], p[0])


print(sw((1, "a")))


# alias dict
type Named[T] = dict[str, T]
n: Named[int] = {"a": 1}


def vals[T](d: Named[T]) -> list[T]:
    return list(d.values())


print(n, vals(n))


# swap rec
def swapn[T, U](a: T, b: U, n: int) -> str:
    return str(a) if n == 0 else swapn(b, a, n - 1)


print(swapn(1, "x", 1), swapn(1, "x", 2))


# kids or
class TreeKidsOr[T]:
    def __init__(self, v: T, kids: "list[TreeKidsOr[T]] | None" = None) -> None:
        self.v = v
        self.kids = kids or []


t_kids_or = TreeKidsOr(1, [TreeKidsOr(2)])
print(len(t_kids_or.kids), t_kids_or.kids[0].v)


# kids or mono
class TreeKidsOrMono:
    def __init__(self, v: int, kids: "list[TreeKidsOrMono] | None" = None) -> None:
        self.v = v
        self.kids = kids or []


t_kids_or_mono = TreeKidsOrMono(1, [TreeKidsOrMono(2)])
print(len(t_kids_or_mono.kids), t_kids_or_mono.kids[0].v)


# kids list
class TreeKidsList[T]:
    def __init__(self, v: T, kids: "list[TreeKidsList[T]]") -> None:
        self.v = v
        self.kids = kids


def flat[T](t: TreeKidsList[T]) -> list[T]:
    out = [t.v]
    for k in t.kids:
        out.extend(flat(k))
    return out


print(
    flat(
        TreeKidsList(1, [TreeKidsList(2, []), TreeKidsList(3, [TreeKidsList(4, [])])])
    ),
    flat(TreeKidsList("a", [])),
)


# rec fn
def rev[T](xs: list[T]) -> list[T]:
    return [] if not xs else rev(xs[1:]) + [xs[0]]


print(rev([1, 2, 3]), rev(["a", "b"]))


# rec mutual
def even[T](xs: list[T]) -> bool:
    return True if not xs else odd(xs[1:])


def odd[T](xs: list[T]) -> bool:
    return False if not xs else even(xs[1:])


print(even([1, 2]), odd(["a", "b"]))


# ann str
TAnnStr = TypeVar("TAnnStr")


def ap_ann_str(v: "TAnnStr", f: "Callable[[TAnnStr], bool]") -> "list[TAnnStr]":
    return [v] if f(v) else []


def pos(n: int) -> bool:
    return n > 0


print(ap_ann_str(1, pos))


# gen chunks
def chunks[T](xs: list[T], n: int) -> Generator[list[T], None, int]:
    for i in range(0, len(xs), n):
        yield xs[i : i + n]
    return len(xs)


print(list(chunks([1, 2, 3], 2)), list(chunks(["a"], 2)))


# dc gen
@dataclass
class P[T]:
    a: T
    b: list[T]


p = P(1, [2])
print(p, p.a + p.b[0], P("x", []) == P("x", []))


# inh gen
class A[T]:
    def __init__(self, v: T) -> None:
        self.v = v

    def get(self) -> T:
        return self.v


class B[U](A[list[U]]):
    def first(self) -> U:
        return self.get()[0]


print(B([1, 2]).first() + 1, B(["a"]).get())


# setdefault
def grp_setdefault[T, K](ks: list[K], v: T) -> dict[K, list[T]]:
    out: dict[K, list[T]] = {}
    for k in ks:
        out.setdefault(k, []).append(v)
    return out


print(grp_setdefault([1, 1, 2], "a"))


# defaultdict
def grp_defaultdict[T, K](ks: list[K], v: T) -> dict[K, list[T]]:
    out: defaultdict[K, list[T]] = defaultdict(list)
    for k in ks:
        out[k].append(v)
    return dict(out)


print(grp_defaultdict([1, 1, 2], "a"))


# deque
def last[T](xs: list[T]) -> list[T]:
    q: deque[T] = deque(maxlen=2)
    for x in xs:
        q.append(x)
    return list(q)


print(last([1, 2, 3]))


# set ops
def both_set_ops[T](a: set[T], b: set[T]) -> set[T]:
    return a & b


print(both_set_ops({1, 2}, {2, 3}))


# proto int
class Src[T](Protocol):
    def nxt(self) -> T: ...


class Count:
    def __init__(self) -> None:
        self.n = 0

    def nxt(self) -> int:
        self.n += 1
        return self.n


class Word:
    def nxt(self) -> str:
        return "w"


def take(s: Src[int]) -> int:
    return s.nxt() + 1


print(take(Count()))
