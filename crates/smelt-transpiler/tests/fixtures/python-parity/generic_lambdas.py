import asyncio
from typing import Awaitable, Callable, TypeVar


# lam infer ret
def ap_lam_infer_ret[T, U](v: T, f: Callable[[T], U]) -> U:
    return f(v)


print(
    ap_lam_infer_ret(1, lambda n: n + 1),
    ap_lam_infer_ret("a", lambda s: s + "!"),
    ap_lam_infer_ret(1, lambda n: str(n)),
)


# lam before
def ap_lam_before[T, U](f: Callable[[T], U], v: T) -> U:
    return f(v)


print(ap_lam_before(lambda n: n + 1, 1))


# lam list t
def keep_lam_list_t[T](xs: list[T], f: Callable[[T], bool]) -> list[T]:
    return [x for x in xs if f(x)]


print(
    keep_lam_list_t([1, 2, 3], lambda n: n > 1),
    keep_lam_list_t(["a", "bb"], lambda s: len(s) > 1),
)


# lam alias
T = TypeVar("T")
Pred = Callable[[T], bool]


def keep_lam_alias(xs: list[T], f: Pred[T]) -> list[T]:
    return [x for x in xs if f(x)]


print(keep_lam_alias([1, 2, 3], lambda n: n > 1))


# lam method
class BoxLamMethod[T]:
    def __init__(self, v: T) -> None:
        self.v = v

    def map[U](self, f: Callable[[T], U]) -> "BoxLamMethod[U]":
        return BoxLamMethod(f(self.v))


print(BoxLamMethod(1).map(lambda n: str(n) + "!").v)


# named method
def sh_named_method(n: int) -> str:
    return str(n) + "!"


class BoxNamedMethod[T]:
    def __init__(self, v: T) -> None:
        self.v = v

    def map[U](self, f: Callable[[T], U]) -> "BoxNamedMethod[U]":
        return BoxNamedMethod(f(self.v))


print(BoxNamedMethod(1).map(sh_named_method).v)


# lam ret callable
def lift_lam_ret_callable[T, U](f: Callable[[T], U]) -> Callable[[list[T]], list[U]]:
    return lambda xs: [f(x) for x in xs]


def sh_lam_ret_callable(n: int) -> str:
    return str(n)


print(lift_lam_ret_callable(sh_lam_ret_callable)([1, 2]))


# lam later
def lift_lam_later[T, U](f: Callable[[T], U]) -> Callable[[list[T]], list[U]]:
    return lambda xs: [f(x) for x in xs]


g_lam_later: Callable[[list[int]], list[int]] = lift_lam_later(lambda n: n + 1)
print(g_lam_later([1, 2]))


# hof lam
def hof_hof_lam[T, U](g: Callable[[Callable[[T], U]], U], f: Callable[[T], U]) -> U:
    return g(f)


def at3_hof_lam(k: Callable[[int], str]) -> str:
    return k(3)


print(hof_hof_lam(at3_hof_lam, lambda n: str(n)))


# hof named
def hof_hof_named[T, U](g: Callable[[Callable[[T], U]], U], f: Callable[[T], U]) -> U:
    return g(f)


def at3_hof_named(k: Callable[[int], str]) -> str:
    return k(3)


def sh_hof_named(n: int) -> str:
    return str(n)


print(hof_hof_named(at3_hof_named, sh_hof_named))


# ret nested
def make[T](v: T) -> Callable[[], Callable[[], T]]:
    return lambda: lambda: v


print(make("a")()(), make(1)()() + 1)


# fwd lam
def inner[T](v: T, f: Callable[[T], T]) -> T:
    return f(v)


def outer[U](v: U, f: Callable[[U], U]) -> tuple[U, U]:
    return (inner(v, f), inner(f(v), f))


print(outer(1, lambda n: n + 1))


# compose
def inc(n: int) -> int:
    return n + 1


def sh_compose(n: int) -> str:
    return str(n)


def comp[A, B, C](f: Callable[[A], B], g: Callable[[B], C]) -> Callable[[A], C]:
    return lambda a: g(f(a))


print(comp(inc, sh_compose)(1), comp(inc, inc)(1))


# async t
async def later[T](v: T) -> T:
    await asyncio.sleep(0)
    return v


async def main_async_t() -> None:
    print(await later(1) + 1, (await later("a")).upper())


asyncio.run(main_async_t())


# async cb
async def run[T, U](v: T, f: Callable[[T], Awaitable[U]]) -> U:
    return await f(v)


async def sh_async_cb(n: int) -> str:
    return str(n)


async def main_async_cb() -> None:
    print(await run(1, sh_async_cb))


asyncio.run(main_async_cb())


# order
def say[T](v: T) -> T:
    print("say", v)
    return v


def f[T](a: T, b: list[T], c: Callable[[T], T]) -> list[T]:
    return [c(a), *b]


print(f(c=lambda n: n, b=[say(2)], a=say(1)))
print(f(c=say, b=[], a=say(1)))


def g_order[T](a: list[T], b: T) -> list[T]:
    a.append(b)
    return a


print(g_order(b=say("x"), a=[]), g_order([], say(3)))


def h[K, V](d: dict[K, list[V]], k: K, v: V) -> dict[K, list[V]]:
    d.setdefault(k, []).append(v)
    return d


print(h({}, "a", 1), h({"q": []}, "q", 2.5))


# raises int
def call(f: Callable[[int], int]) -> int:
    return f(1)


def bad(n: int) -> int:
    raise ValueError("no")


try:
    print(call(bad))
except ValueError as e:
    print(e)
