from collections.abc import Callable
from functools import wraps
from typing import Any, TypeVar


# fn1
def plain(a: int) -> int:
    return a + 1


def named(f: Callable[[int], int]) -> str:
    return f.__name__  # ty: ignore[missing-attribute]


def loud_fn1[**P, R](f: Callable[P, R]) -> Callable[P, R]:

    @wraps(f)
    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        print("call", f.__name__)  # ty: ignore[missing-attribute]
        return f(*args, **kwargs)

    return inner


def quiet[**P, R](f: Callable[P, R]) -> Callable[P, R]:

    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        return f(*args, **kwargs)

    return inner


@loud_fn1
def add_fn1(a: int, b: int = 5) -> int:
    return a + b


@quiet
def sub(a: int) -> int:
    return a - 1


table_fn1: list[Callable[[int], int]] = []


def register(f: Callable[[int], int]) -> Callable[[int], int]:
    table_fn1.append(f)
    return f


@register
def twice(a: int) -> int:
    return a * 2


def outer() -> None:

    def local(a: int) -> int:
        b = a * 3
        return b

    @register
    def kept(a: int) -> int:
        return a * 4

    @loud_fn1
    def shout(a: int, b: int = 2) -> str:
        return "x" * a * b

    print(local.__name__, named(local), kept.__name__, named(kept))
    print(kept(2), shout(2), shout(b=1, a=1), shout.__name__)


print(plain.__name__, named(plain), named(lambda x: x))
print(add_fn1(1, 2), add_fn1(1), add_fn1(b=3, a=4), add_fn1.__name__)
print(sub(3), sub.__name__, named(sub))
print(twice(2), twice.__name__, twice is table_fn1[0], [f.__name__ for f in table_fn1])  # ty: ignore[missing-attribute]
outer()
print([f(10) for f in table_fn1], [f.__name__ for f in table_fn1])  # ty: ignore[missing-attribute]


# fn2
log: list[str] = []


def logged[**P, R](f: Callable[P, R]) -> Callable[P, R]:
    log.append(f"wrap {f.__name__}")  # ty: ignore[missing-attribute]

    @wraps(f)
    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        log.append(f.__name__)  # ty: ignore[missing-attribute]
        return f(*args, **kwargs)

    return inner


def repeat[**P](times: int) -> Callable[[Callable[P, int]], Callable[P, int]]:

    def decorate(f: Callable[P, int]) -> Callable[P, int]:

        def inner(*args: P.args, **kwargs: P.kwargs) -> int:
            total = 0
            for _ in range(times):
                total += f(*args, **kwargs)
            return total

        return inner

    return decorate


class Counter:
    def __init__(self, start: int) -> None:
        self.n = start

    @logged
    def up(self, by: int = 1) -> int:
        self.n += by
        return self.n

    @logged
    @repeat(3)
    def down(self, by: int) -> int:
        self.n -= by
        return self.n

    def both(self) -> int:
        return self.up() + self.up(by=4) + self.down(1)


class Loud(Counter):
    def both(self) -> int:
        return -self.up(2)


c = Counter(10)
print(c.up(), c.up(5), c.up(by=2), c.n)
print(c.down(2), c.n)
print(c.both(), c.n)
d = Loud(1)
print(d.both(), d.up(), d.n)
print(log)


# deco f effect
seen_deco_f_effect: list[str] = []


def reg_deco_f_effect[F: Callable[..., object]](f: F) -> F:
    seen_deco_f_effect.append("reg")
    return f


@reg_deco_f_effect
def add_deco_f_effect(a: int, b: int) -> int:
    return a + b


print(add_deco_f_effect(1, 2), seen_deco_f_effect)


# deco legacy f
F = TypeVar("F", bound=Callable[..., Any])
names: dict[str, int] = {}


def reg_deco_legacy_f(n: int) -> Callable[[F], F]:

    def deco(f: F) -> F:
        names["f"] = n
        return f

    return deco


@reg_deco_legacy_f(3)
def add_deco_legacy_f(a: int, b: int) -> int:
    return a + b


print(add_deco_legacy_f(1, 2), names)


# deco mono effect
seen_deco_mono_effect: list[str] = []


def reg_deco_mono_effect(f: Callable[[int], int]) -> Callable[[int], int]:
    seen_deco_mono_effect.append("reg")
    return f


@reg_deco_mono_effect
def inc_deco_mono_effect(a: int) -> int:
    return a + 1


print(inc_deco_mono_effect(1), seen_deco_mono_effect)


# deco state
def count[T](f: Callable[[T], T]) -> Callable[[T], T]:
    n = 0

    def inner(v: T) -> T:
        nonlocal n
        n += 1
        print(n)
        return f(v)

    return inner


@count
def a(x: int) -> int:
    return x


@count
def b(x: str) -> str:
    return x


a(1)
a(2)
b("q")


# deco t
def same[T](f: Callable[[T], T]) -> Callable[[T], T]:

    def inner(v: T) -> T:
        return f(f(v))

    return inner


@same
def inc_deco_t(n: int) -> int:
    return n + 1


@same
def ex(s: str) -> str:
    return s + "!"


print(inc_deco_t(1), ex("a"))


# deco table
table_deco_table: dict[str, Callable[[int], int]] = {}


def on(name: str) -> Callable[[Callable[[int], int]], Callable[[int], int]]:

    def deco(f: Callable[[int], int]) -> Callable[[int], int]:
        table_deco_table[name] = f
        return f

    return deco


@on("a")
def inc_deco_table(n: int) -> int:
    return n + 1


print(table_deco_table["a"](1), inc_deco_table(2))


# d7 decorator wraps
def loud_d7_decorator_wraps[**P](f: Callable[P, str]) -> Callable[P, str]:

    @wraps(f)
    def run(*args: P.args, **kwargs: P.kwargs) -> str:
        return f(*args, **kwargs).upper()

    return run


@loud_d7_decorator_wraps
def name(s: str, n: int = 1) -> str:
    return s * n


class C:
    def __init__(self, p: str) -> None:
        self.p = p

    @loud_d7_decorator_wraps
    def say(self, s: str) -> str:
        return self.p + s


print(name("a", n=2), name("b"), C("x").say("y"))


def one_more(f: Callable[[int], int]) -> Callable[[int], int]:
    def run(n: int) -> int:
        return f(n) + 1

    return run


@one_more
def plain_number(n: int) -> int:
    return n


def named_after(k: int) -> str:
    @wraps(plain_number)
    def inner(n: int) -> int:
        return n * k

    return inner.__name__


print(named_after(2))


# answers another type than the function's own
def beside[T, R](tag: T) -> Callable[[Callable[[T], R]], Callable[[T], tuple[T, R]]]:
    def deco(f: Callable[[T], R]) -> Callable[[T], tuple[T, R]]:
        def run(x: T) -> tuple[T, R]:
            return (tag, f(x))

        return run

    return deco


@beside(7)
def spelled(n: int) -> str:
    return str(n)


@beside("k")
def measured(s: str) -> float:
    return len(s) * 0.5


print(spelled(5), measured("abc"))
