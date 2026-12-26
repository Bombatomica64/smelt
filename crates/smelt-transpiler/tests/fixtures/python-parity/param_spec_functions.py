import asyncio
from collections.abc import Callable
from functools import wraps
from typing import Awaitable, Concatenate, Generic, ParamSpec, TypeVar


# ps2
def run_ps2[**P, R](f: Callable[P, R], *args: P.args, **kwargs: P.kwargs) -> R:
    print("run")
    return f(*args, **kwargs)


def loud_ps2[**P, R](f: Callable[P, R]) -> Callable[P, R]:

    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        print("call")
        return f(*args, **kwargs)

    return inner


class Point:
    def __init__(self, x: int, y: int) -> None:
        self.x = x
        self.y = y

    def moved(self, by: int) -> int:
        return self.x + by


def raw(a: int, b: int = 2) -> int:
    return a + b


add_ps2 = loud_ps2(raw)
p = Point(1, 2)
print(
    run_ps2(str.upper, "a"),
    run_ps2(len, [1, 2]),
    run_ps2(p.moved, 4),
    run_ps2(Point, 5, 6).y,
)
print(run_ps2(lambda a, b: a * b, 3, 4), run_ps2(raw, 1), run_ps2(raw, 1, b=5))
print(add_ps2(1), add_ps2(1, 5))


def local() -> None:
    twice = loud_ps2(raw)
    print(twice(3), twice(3, 3), loud_ps2(raw)(4))


local()


# ps async
def tr[**P, R](f: Callable[P, Awaitable[R]]) -> Callable[P, Awaitable[R]]:

    async def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        print("in")
        return await f(*args, **kwargs)

    return inner


@tr
async def add_ps_async(a: int, b: int) -> int:
    return a + b


async def main() -> None:
    print(await add_ps_async(1, 2))


asyncio.run(main())


# ps call kw
def run_ps_call_kw[**P, R](f: Callable[P, R], *args: P.args, **kwargs: P.kwargs) -> R:
    return f(*args, **kwargs)


def add_ps_call_kw(a: int, b: int = 10, *, c: int = 0) -> int:
    return a + b + c


print(
    run_ps_call_kw(add_ps_call_kw, 1),
    run_ps_call_kw(add_ps_call_kw, 1, b=5),
    run_ps_call_kw(add_ps_call_kw, 1, c=7),
)


# ps call pos
def run_ps_call_pos[**P, R](f: Callable[P, R], *args: P.args, **kwargs: P.kwargs) -> R:
    return f(*args, **kwargs)


def add_ps_call_pos(a: int, b: int) -> int:
    return a + b


print(run_ps_call_pos(add_ps_call_pos, 1, 2))


# ps concat
def withn[**P, R](f: Callable[Concatenate[int, P], R]) -> Callable[P, R]:

    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        return f(7, *args, **kwargs)

    return inner


@withn
def add_ps_concat(n: int, s: str) -> str:
    return s + str(n)


print(add_ps_concat("a"))


# ps deco fn
def loud_ps_deco_fn[**P, R](f: Callable[P, R]) -> Callable[P, R]:

    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        print("call")
        return f(*args, **kwargs)

    return inner


def add_ps_deco_fn(a: int, b: int) -> int:
    return a + b


g = loud_ps_deco_fn(add_ps_deco_fn)
print(g(1, 2))


# ps deco kw
def loud_ps_deco_kw[**P, R](f: Callable[P, R]) -> Callable[P, R]:

    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        print("call")
        return f(*args, **kwargs)

    return inner


@loud_ps_deco_kw
def add_ps_deco_kw(a: int, b: int = 5) -> int:
    return a + b


print(add_ps_deco_kw(1), add_ps_deco_kw(1, b=2), add_ps_deco_kw(a=3))


# ps deco
def loud_ps_deco[**P, R](f: Callable[P, R]) -> Callable[P, R]:

    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        print("call")
        return f(*args, **kwargs)

    return inner


@loud_ps_deco
def add_ps_deco(a: int, b: int) -> int:
    return a + b


@loud_ps_deco
def hi(s: str) -> str:
    return "hi " + s


print(add_ps_deco(1, 2), hi("x"))


# ps deco ret
def lst[**P, R](f: Callable[P, R]) -> Callable[P, list[R]]:

    def inner(*args: P.args, **kwargs: P.kwargs) -> list[R]:
        return [f(*args, **kwargs)]

    return inner


@lst
def add_ps_deco_ret(a: int, b: int) -> int:
    return a + b


print(add_ps_deco_ret(1, 2))


# ps factory
def times[**P, R](n: int) -> Callable[[Callable[P, R]], Callable[P, list[R]]]:

    def deco(f: Callable[P, R]) -> Callable[P, list[R]]:

        def inner(*args: P.args, **kwargs: P.kwargs) -> list[R]:
            return [f(*args, **kwargs) for _ in range(n)]

        return inner

    return deco


@times(2)
def add_ps_factory(a: int, b: int) -> int:
    return a + b


print(add_ps_factory(1, 2))


# ps method
def loud_ps_method[**P, R](f: Callable[P, R]) -> Callable[P, R]:

    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        print("call")
        return f(*args, **kwargs)

    return inner


class K:
    def __init__(self) -> None:
        self.n = 1

    @loud_ps_method
    def up(self, d: int) -> int:
        self.n += d
        return self.n


k = K()
print(k.up(2), k.up(3))


# ps wraps
def loud_ps_wraps[**P, R](f: Callable[P, R]) -> Callable[P, R]:

    @wraps(f)
    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        print("call")
        return f(*args, **kwargs)

    return inner


@loud_ps_wraps
def add_ps_wraps(a: int, b: int) -> int:
    return a + b


print(add_ps_wraps(1, 2), add_ps_wraps.__name__)


# b11 paramspec
def logged[**P, R](f: Callable[P, R]) -> Callable[P, R]:

    def run(*args: P.args, **kwargs: P.kwargs) -> R:
        print("call")
        return f(*args, **kwargs)

    return run


@logged
def add_b11_paramspec(a: int, b: int) -> int:
    return a + b


@logged
def greet_b11_paramspec(name: str, loud: bool = False) -> str:
    return name.upper() if loud else name


print(
    add_b11_paramspec(1, 2),
    greet_b11_paramspec("a", loud=True),
    greet_b11_paramspec("b"),
)


# b13 concatenate
def with_one[**P, R](f: Callable[Concatenate[int, P], R]) -> Callable[P, R]:

    def run(*args: P.args, **kwargs: P.kwargs) -> R:
        return f(1, *args, **kwargs)

    return run


@with_one
def join(n: int, s: str) -> str:
    return s * (n + 1)


print(join("ab"))


# psc
Q = ParamSpec("Q")
S = TypeVar("S")


class TaskPsc[**P, R]:
    def __init__(self, f: Callable[P, R], name: str) -> None:
        self.f = f
        self.name = name
        self.count = 0

    def run(self, *args: P.args, **kwargs: P.kwargs) -> R:
        self.count += 1
        return self.f(*args, **kwargs)

    def __call__(self, *args: P.args, **kwargs: P.kwargs) -> R:
        print("call", self.name)
        return self.run(*args, **kwargs)


class Hook(Generic[Q]):
    def __init__(self) -> None:
        self.listeners: list[Callable[Q, None]] = []

    def add(self, f: Callable[Q, None]) -> None:
        self.listeners.append(f)

    def fire(self, *args: Q.args, **kwargs: Q.kwargs) -> None:
        for f in self.listeners:
            f(*args, **kwargs)


def add_psc(a: int, b: int = 10) -> int:
    return a + b


def greet_psc(name: str, /) -> str:
    return f"hi {name}"


def nothing() -> str:
    return "none"


def as_task[**P, R](f: Callable[P, R]) -> TaskPsc[P, R]:
    return TaskPsc(f, "made")


t = TaskPsc(add_psc, "add")
print(t.run(1, 2), t.run(1), t(3, 4), t.count)
print(TaskPsc(greet_psc, "g").run("a"), TaskPsc(nothing, "n")())
made = as_task(greet_psc)
print(made("b"), made.count)
tasks: list[TaskPsc[[str], str]] = [TaskPsc(greet_psc, "one"), made]
print([task.run("x") for task in tasks])


def show(n: int, s: str) -> None:
    print("show", n, s)


def other(n: int, s: str) -> None:
    print("other", s * n)


hook = Hook[[int, str]]()
hook.add(show)
hook.add(other)
hook.fire(2, "z")
hook.add(lambda n, s: print("lambda", n + 1, s))
hook.fire(3, "y")


# ps class
class TaskPsClass[**P, R]:
    def __init__(self, f: Callable[P, R]) -> None:
        self.f = f

    def run(self, *args: P.args, **kwargs: P.kwargs) -> R:
        return self.f(*args, **kwargs)


def add_ps_class(a: int, b: int) -> int:
    return a + b


print(TaskPsClass(add_ps_class).run(1, 2))


# typed by the call of what a call answers
class Held[T]:
    def __init__(self, v: T, nxt: "Held[T] | None" = None) -> None:
        self.v = v
        self.nxt = nxt

    def all(self) -> list[T]:
        return [self.v] + (self.nxt.all() if self.nxt else [])


def doubled[**P, R](f: Callable[P, R]) -> Callable[P, list[R]]:
    def run(*args: P.args, **kwargs: P.kwargs) -> list[R]:
        return [f(*args, **kwargs), f(*args, **kwargs)]

    return run


def lifted[T, U](f: Callable[[T], U]) -> Callable[[Held[T]], Held[U]]:
    return lambda h: Held(f(h.v))


def chained[A, B, C](f: Callable[[A], B], g: Callable[[B], C]) -> Callable[[A], C]:
    return lambda a: g(f(a))


def same[T](v: T) -> T:
    return v


print(doubled(lambda s: s + "!")("a"), lifted(lambda n: n + 1)(Held(2)).v)
print(chained(len, str)("abc"), chained(same, lambda n: n + 1)(1), list(map(same, [1])))
print(Held(1, Held(2)).all(), Held("a").all())
