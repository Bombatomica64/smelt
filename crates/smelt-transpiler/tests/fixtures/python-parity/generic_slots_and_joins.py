from typing import Generic, NamedTuple, TypeVar


# nt gen
class PNtGen[T](NamedTuple):
    a: T
    n: int


p = PNtGen("x", 2)
print(p.a.upper(), p.n, p)


# slots gen
class PSlotsGen[T]:
    __slots__ = ("_v",)

    def __init__(self, v: T) -> None:
        self._v = v

    def get(self) -> T:
        return self._v


print(PSlotsGen(1).get() + 1, PSlotsGen("a").get())


# join lits
def pair_join_lits[T](a: T, b: T) -> list[T]:
    return [a, b]


print(pair_join_lits(1, "a"))


# join float
def pair_join_float[T](a: T, b: T) -> list[T]:
    return [a, b]


print(pair_join_float(1, 2.5))


# join none
def pair_join_none[T](a: T, b: T) -> list[T]:
    return [a, b]


print(pair_join_none(None, 3))


# join sub
class AJoinSub:
    def n(self) -> str:
        return "AJoinSub"


class BJoinSub(AJoinSub):
    def n(self) -> str:
        return "BJoinSub"


class CJoinSub(AJoinSub):
    def n(self) -> str:
        return "CJoinSub"


def pick_join_sub[T](a: T, b: T, f: bool) -> T:
    return a if f else b


print(
    pick_join_sub(AJoinSub(), BJoinSub(), False).n(),
    pick_join_sub(BJoinSub(), AJoinSub(), True).n(),
)


# join sib
class AJoinSib:
    def n(self) -> str:
        return "AJoinSib"


class BJoinSib(AJoinSib):
    def n(self) -> str:
        return "BJoinSib"


class CJoinSib(AJoinSib):
    def n(self) -> str:
        return "CJoinSib"


def pick_join_sib[T](a: T, b: T, f: bool) -> T:
    return a if f else b


print(pick_join_sib(BJoinSib(), CJoinSib(), False).n())


# opt param
def first_or[T](items: list[T], other: T | None) -> T | None:
    return items[0] if items else other


e: list[int] = []
print(first_or([1], None), first_or(e, 3), first_or(["a"], None))


# opt t none
def orr[T](v: T | None, d: T) -> T:
    return d if v is None else v


def g_opt_t_none(b: bool) -> str | None:
    return "x" if b else None


print(orr(g_opt_t_none(True), "d"), orr(g_opt_t_none(False), "d"), orr(None, 3))


# union ret
def res[T, E](ok: T, err: E, good: bool) -> T | E:
    return ok if good else err


print(res(1, "e", True), res(1, "e", False), res(1, 2, True))


# dflt class
class Box[T = int]:
    def __init__(self, v: T) -> None:
        self.v = v


def f_dflt_class(b: Box) -> int:
    return b.v + 1


print(f_dflt_class(Box(3)), Box("a").v)


# dflt ref
class PDfltRef[A, B = A]:
    def __init__(self, a: A, b: B) -> None:
        self.a, self.b = (a, b)


def f_dflt_ref(p: PDfltRef[int]) -> int:
    return p.a + p.b


print(f_dflt_ref(PDfltRef(1, 2)))


# dflt unfilled
class St[T = str]:
    def __init__(self) -> None:
        self.xs: list[T] = []

    def add(self, x: T) -> None:
        self.xs.append(x)


s = St()
s.add("a")
print(s.xs[0].upper())


# joins
def pair_joins[T](a: T, b: T) -> list[T]:
    return [a, b]


def one[T](a: T, b: T) -> T:
    return b


print(
    pair_joins(True, 2),
    pair_joins(2, False),
    pair_joins(1.5, 2),
    pair_joins((1, 2), (1.5, 2)),
    pair_joins([1], [2.5]),
    pair_joins(1, None),
)


def loc() -> None:
    x = pair_joins(1, 2.5)
    print(x)


loc()
print(one(1.5, 2) + 1, pair_joins(1, 2.5)[0] + 1)
z: int | str = one("a", 3)
print(z)


# dflt
D = TypeVar("D", default=str)


class Bag(Generic[D]):
    def __init__(self) -> None:
        self.xs: list[D] = []

    def add(self, x: D) -> "Bag[D]":
        self.xs.append(x)
        return self


class Tab[K, V = list[K], W = int]:
    def __init__(self, k: K) -> None:
        self.k = k
        self.v: list[V] = []
        self.w: list[W] = []


b = Bag().add("a")
print(b.xs[0].upper())


def f_dflt(t: Tab[int]) -> int:
    t.v.append([t.k])
    t.w.append(4)
    return t.v[0][0] + t.w[0]


print(f_dflt(Tab(3)))


def g_dflt(b: Bag) -> str:
    return b.xs[0].title()


print(g_dflt(b))


# args t
def many_args_t[T](*items: T) -> list[T]:
    return list(items)


print(many_args_t(1, 2), many_args_t("a"))


# args star
def many_args_star[T](*items: T) -> list[T]:
    return list(items)


xs_args_star = [1, 2]
print(many_args_star(*xs_args_star, 3), many_args_star(*xs_args_star))


# kwargs t
def kw_kwargs_t[T](**items: T) -> dict[str, T]:
    return items


print(kw_kwargs_t(a=1, b=2), kw_kwargs_t(**{"z": "q"}))


# star mixed
def mk[A, B](a: A, b: B) -> str:
    return str(a) + str(b)


print(mk(*(1, "z")))


# tuple t
def sw[A, B](p: tuple[A, B]) -> tuple[B, A]:
    return (p[1], p[0])


print(sw((1, "a")), sw(("x", 2.5)))


# spread
def many_spread[T](*items: T) -> list[T]:
    return list(items)


def three(a: int, b: str, c: float = 0.5) -> str:
    return f"{a}{b}{c}"


def kw_spread[T](*a: T, **k: T) -> str:
    return f"{list(a)} {list(k.items())}"


xs_spread = [1, 2]
t = (1, "b")
print(
    many_spread(*xs_spread, 3),
    many_spread(0, *xs_spread),
    many_spread(*xs_spread, *xs_spread),
    many_spread(*"ab"),
    many_spread(*[]),
    [*xs_spread, 9],
    [0, *xs_spread],
    [*"ab", "c"],
)
print(three(*t), three(*t, 1.5), three(*t, c=2.5), three(*(3, "z")))
print(
    kw_spread(1, *xs_spread, k=5),
    kw_spread(**{"a": 1}),
    kw_spread("s", z="t", **{"y": "u"}),
)


def show(*xs: int) -> None:
    print(len(xs), sum(xs))


show(*xs_spread)
show(*(x * 2 for x in xs_spread), 1)


# a bool beside an int and beside a float
def shown_bool_float(v: bool | float) -> None:
    print(v)


bools: list[int] = pair_join_float(1, True)
bools.extend(pair_join_float(3, False))
shown_bool_float(True)
print(
    bools,
    sum(pair_join_float(1, True)),
    pair_join_float(True, 2.5),
    pair_join_float(2.5, False),
)
