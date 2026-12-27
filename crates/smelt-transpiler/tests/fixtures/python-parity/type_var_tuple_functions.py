import asyncio
from typing import Awaitable, Callable, TypeVarTuple, Unpack


# tv fn
Us = TypeVarTuple("Us")


def tup_tv_fn[*Ts](*a: *Ts) -> tuple[*Ts,]:
    return a


def flip_tv_fn[A, *Ts](first: A, *rest: *Ts) -> tuple[*Ts, A]:
    return (*rest, first)


def tail_tv_fn[A, *Ts](t: tuple[A, *Ts]) -> tuple[*Ts,]:
    return t[1:]


def wrap[*Ts, Z](t: tuple[*Ts,], last: Z) -> tuple[int, *Ts, Z]:
    return (0, *t, last)


def old(*a: Unpack[Us]) -> tuple[Unpack[Us]]:
    print(len(a))
    return a


def add_tv_fn(a: int, b: str) -> str:
    return b * a


def call_tv_fn[*Ts, R](f: Callable[[*Ts], R], *a: *Ts) -> R:
    return f(*a)


def apply[*Ts, R](f: Callable[[int, *Ts], R], a: tuple[*Ts,]) -> R:
    return f(7, *a)


def bind[*Ts, R](f: Callable[[*Ts], R]) -> Callable[[*Ts], R]:

    def inner(*args: *Ts) -> R:
        print("args", args)
        return f(*args)

    return inner


def several[*Ts](*a: *Ts, sep: str = "-", n: int) -> str:
    return sep.join([str(x) for x in range(n)]) + str(a)


def through[*Ts](*a: *Ts) -> tuple[*Ts,]:
    return tup_tv_fn(*a)


def two[*A, *B](a: tuple[*A,], b: tuple[*B,]) -> tuple[tuple[*A,], tuple[*B,]]:
    return (a, b)


def rec[T, *Ts](first: T, *rest: *Ts) -> int:
    return 1 + len(rest)


def fixed(*a: *tuple[int, str]) -> str:
    return a[1] * a[0]


def many(*a: *tuple[int, ...]) -> int:
    return sum(a)


print(tup_tv_fn(1, "a"), tup_tv_fn(), tup_tv_fn(2.5))
print(flip_tv_fn(1, "a", 2.5), flip_tv_fn("x"))
print(tail_tv_fn((1, "a", 2.5)), tail_tv_fn(("q",)))
print(wrap((1, "a"), None), wrap((), [1]))
print(old(1, "b"), old())
print(
    call_tv_fn(add_tv_fn, 2, "x"),
    call_tv_fn(lambda a, b: a + b, 1, 2),
    call_tv_fn(lambda: 5),
)
print(apply(lambda n, s: s * n, ("ab",)), apply(add_tv_fn, ("c",)))
print(bind(add_tv_fn)(3, "y"))
bound = bind(add_tv_fn)
print(bound(1, "z"))
print(several(1, "a", n=2), several(n=3, sep="+"))
print(through(1, 2, "c"))
print(two((1,), ("a", 2)))
print(rec(1), rec(1, 2, 3))
print(fixed(3, "f"), many(1, 2, 3), many())


# tx loop
def show[*Ts](*a: *Ts) -> None:
    for x in a:
        print(x)
    for i, x in enumerate(a):
        print(i, x)
    print(len(a), [str(x) for x in a], a == a, list(a))
    if a:
        print("some")


def last[*Ts, L](t: tuple[*Ts, L]) -> L:
    return t[-1]


def swap[A, B, *Ts](t: tuple[A, B, *Ts]) -> tuple[B, A, *Ts]:
    a, b, *rest = t
    return (b, a, *t[2:])


show(1, "a")
show(2)
show()
print(last((1, 2, "z")), swap((1, "b", 2.5, None)))


# tx async
async def retry[*Ts, R](
    f: Callable[[*Ts], Awaitable[R]], *args: *Ts, times: int = 2
) -> R:
    for i in range(times - 1):
        print("try", i)
    return await f(*args)


async def work(a: int, b: str) -> str:
    return b * a


async def main() -> None:
    print(await retry(work, 2, "z"))
    print(await retry(work, 1, "k", times=3))


asyncio.run(main())


# tx alias
type Tagged[*Ts] = tuple[str, *Ts]
type Handler[*Ts] = Callable[[*Ts], None]


def tag(n: int) -> Tagged[int, bool]:
    return ("t", n, n > 1)


def run(h: Handler[int, str]) -> None:
    h(1, "q")


def tagged[*Ts](*a: *Ts) -> Tagged[*Ts,]:
    return ("g", *a)


print(tag(2))
run(lambda a, b: print(a, b))
print(tagged(1, 2.5), tagged())


# tvt args
def tup_tvt_args[*Ts](*a: *Ts) -> tuple[*Ts,]:
    return a


print(tup_tvt_args(1, "a"), tup_tvt_args())


# tvt cb
def call_tvt_cb[*Ts, R](f: Callable[[*Ts], R], *a: *Ts) -> R:
    return f(*a)


def add_tvt_cb(a: int, b: str) -> str:
    return b * a


print(call_tvt_cb(add_tvt_cb, 2, "x"))


# tvt flip
def flip_tvt_flip[A, *Ts](first: A, *rest: *Ts) -> tuple[*Ts, A]:
    return (*rest, first)


print(flip_tvt_flip(1, "a", 2.5), flip_tvt_flip("x"))


# tvt tuple
def tail_tvt_tuple[A, *Ts](t: tuple[A, *Ts]) -> tuple[*Ts,]:
    return t[1:]


print(tail_tvt_tuple((1, "a", 2.5)))


# tz2
class Row[*Ts]:
    def __init__(self, *cells: *Ts) -> None:
        self.cells: tuple[*Ts,] = cells


def add_tz2[*Ts, N](r: Row[*Ts,], n: N) -> Row[*Ts, N]:
    return Row(*r.cells, n)


print(add_tz2(Row(1, "a"), 2.5).cells)


# An index and a step on a tuple of several types.
pair: tuple[str, int] = ("Ada", 1)
mixed = (1, "b", 3)
for i in range(2):
    item: str | int = pair[i]
    print(item, mixed[0:2:1], mixed[::-1])
