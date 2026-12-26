import asyncio
from collections.abc import Callable, Iterator, Sequence
from functools import cache, lru_cache
from typing import TypeVar, no_type_check


# nd1
def counter(
    start: int, step: int = 1
) -> tuple[Callable[[], int], Callable[[int], None]]:
    n = start

    def nx() -> int:
        nonlocal n
        n += step
        return n

    def put(v: int) -> None:
        nonlocal n
        n = v

    return (nx, put)


a_nd1, put_a = counter(0)
b_nd1, _ = counter(10, 5)
a_nd1()
print(a_nd1(), b_nd1())
put_a(50)
print(a_nd1(), b_nd1())


def fact(n: int) -> int:

    def go(k: int, acc: int = 1) -> int:
        if k <= 1:
            return acc
        return go(k - 1, acc * k)

    return go(n)


print(fact(5), fact(1))


def walk(tree: dict[str, list[str]], root: str) -> list[str]:
    seen: list[str] = []

    def visit(node: str, depth: int = 0) -> None:
        if node in seen:
            return
        seen.append(node)
        for child in tree.get(node, []):
            visit(child, depth + 1)

    visit(root)
    return seen


print(walk({"a": ["b", "c"], "b": ["d"], "c": ["d"]}, "a"))


def sees_later_store() -> int:
    x = 1

    def read() -> int:
        return x

    x = 5
    return read()


print(sees_later_store())


def first_even(xs: list[int]) -> int | None:

    def pick(items: list[int]) -> int | None:
        for item in items:
            if item % 2 == 0:
                return item
        return None

    found = pick(xs)
    if found is None:
        return None
    return found * 10


print(first_even([1, 3, 4]), first_even([1]))


def shared_default() -> list[int]:

    def add(v: int, into: list[int] = []) -> list[int]:
        into.append(v)
        return into

    add(1)
    add(2)
    return add(3)


print(shared_default())


def handler(s: str) -> str:

    def parse(t: str) -> int:
        try:
            return int(t)
        except ValueError:
            return -1

    return f"{parse(s)}"


print(handler("4"), handler("x"))


def chosen(flag: bool) -> int:
    if flag:

        def f(x: int) -> int:
            y = x + 1
            return y
    else:

        def f(x: int) -> int:
            y = x * 100
            return y

    return f(3)


print(chosen(True), chosen(False))


def deep() -> list[int]:
    total = 0

    def outer(v: int) -> int:

        def inner(w: int) -> int:
            nonlocal total
            total += w
            return total

        inner(v)
        return inner(v)

    return [outer(1), outer(2), total]


print(deep())


def even(n: int) -> bool:

    def is_even(k: int) -> bool:
        if k == 0:
            return True
        return is_odd(k - 1)

    def is_odd(k: int) -> bool:
        if k == 0:
            return False
        return is_even(k - 1)

    return is_even(n)


print(even(4), even(7))


# nd2
def gen(n: int) -> list[int]:

    def squares(k: int) -> Iterator[int]:
        for i in range(k):
            yield (i * i + n)

    return list(squares(4))


print(gen(1))


async def main() -> None:
    total = 0

    async def add(v: int) -> int:
        nonlocal total
        await asyncio.sleep(0)
        total += v
        return total

    print(await add(2))
    print(await asyncio.gather(add(1), add(5)))
    print(total)


asyncio.run(main())


# nd3
def show_nd3(a: int, b: int) -> None:
    print(a, b)


def outer_nd3() -> None:
    n = 1

    def bump(by: int = 10) -> int:
        nonlocal n
        n += by
        return n

    show_nd3(b=bump(), a=n)
    show_nd3(b=n, a=bump())
    show_nd3(n, bump())
    print(n + bump(), bump() + n)
    print(n, bump(), n)
    xs = [n, bump(), n]
    print(xs, (n, bump()), {n: bump()})
    print(f"{n} {bump()} {n}")


outer_nd3()


class Tally:
    def __init__(self) -> None:
        self.total = 0

    def run(self, xs: list[int]) -> int:
        last: int | None = None

        def one(x: int) -> None:
            nonlocal last
            self.total += x
            last = x

        for x in xs:
            one(x)
        if last is None:
            return -1
        return self.total * last


t = Tally()
print(t.run([]), t.run([2, 3]), t.total)


def reset() -> None:
    held: int | None = 4

    def clear() -> None:
        nonlocal held
        held = None

    if held is not None:
        print(held + 1)
        clear()
        print(held)
        try:
            print(held + 1)
        except TypeError:
            print("TypeError")


reset()


def grown(limit: int) -> list[str]:
    out: list[str] = []

    def emit(prefix: str) -> None:
        if len(prefix) == limit:
            out.append(prefix)
            return
        for c in "ab":
            emit(prefix + c)

    emit("")
    return out


print(grown(2))


def memo(n: int) -> int:
    cache: dict[int, int] = {}

    def fib(k: int) -> int:
        if k < 2:
            return k
        if k not in cache:
            cache[k] = fib(k - 1) + fib(k - 2)
        return cache[k]

    return fib(n)


print(memo(50))


def raising(n: int) -> str:

    def check(k: int) -> None:
        if k > 2:
            raise ValueError(f"big {k}")

    try:
        check(n)
    except ValueError as e:
        return str(e)
    return "ok"


print(raising(1), raising(3))


def looped() -> list[int]:
    fs: list[Callable[[int], int]] = []
    for i in range(3):

        def f(x: int, i: int = i) -> int:
            y = x + i
            return y

        fs.append(f)
    return [g(10) for g in [fs[0], fs[2]]]


print(looped())


# nl1
def show_nl1(a: int, b: int) -> None:
    print(a, b)


def outer_nl1() -> None:
    n = 1

    def bump() -> int:
        nonlocal n
        n += 10
        return n

    show_nl1(b=bump(), a=n)
    show_nl1(b=n, a=bump())


outer_nl1()


# ow nonlocal
def f() -> None:
    n: int = 5

    def g() -> None:
        nonlocal n
        n = True

    g()
    print(n)


f()


# clo state nongen
def mk_clo_state_nongen() -> Callable[[], int]:
    n = 0

    def nx() -> int:
        nonlocal n
        n += 1
        return n

    return nx


a_clo_state_nongen, b_clo_state_nongen = (mk_clo_state_nongen(), mk_clo_state_nongen())
a_clo_state_nongen()
print(a_clo_state_nongen(), b_clo_state_nongen())


# clo stmt
def mk_clo_stmt[T](v: T) -> Callable[[T], list[T]]:
    seen = [v]

    def add(x: T) -> list[T]:
        seen.append(x)
        return seen

    return add


a_clo_stmt = mk_clo_stmt(1)
b_clo_stmt = mk_clo_stmt("x")
a_clo_stmt(2)
print(a_clo_stmt(3), b_clo_stmt("y"))


# ng1
V = TypeVar("V")


def outer_ng1(n: int, tag: str) -> str:

    def wrap[T](v: T, times: int = 1) -> list[T]:
        print(tag, times)
        return [v] * times

    def twice[T](v: T) -> list[list[T]]:
        return [wrap(v), wrap(v, times=2)]

    return str(wrap(n)) + str(twice("a")) + str(wrap([n], 2))


def legacy(xs: list[int]) -> list[str]:

    def show(v: V, f: Callable[[V], str]) -> str:
        return f(v)

    return [show(x, lambda n: str(n + 1)) for x in xs] + [show("s", str.upper)]


def of_outer[T](items: list[T], label: str) -> dict[str, T]:

    def pair[U](left: T, right: U) -> tuple[T, U]:
        return (left, right)

    first, name = pair(items[0], label)
    return {name: first}


def as_value(xs: list[int]) -> list[int]:

    def same[T](v: T) -> T:
        return v

    print(same("text"), same.__name__)
    return list(map(same, xs))


def recursive(n: int) -> int:

    def depth[T](v: T, left: int) -> int:
        return 0 if left == 0 else 1 + depth(v, left - 1)

    return depth("x", n) + depth(n, 2)


class Box[T]:
    def __init__(self, v: T) -> None:
        self.v = v

    def pairs(self, n: int) -> list[tuple[int, T]]:

        def tagged[U](u: U) -> list[tuple[int, U]]:
            return [(i, u) for i in range(n)]

        return tagged(self.v)


print(outer_ng1(1, "t"))
print(legacy([1, 2]))
print(of_outer([1.5], "k"), of_outer(["a"], "z"))
print(as_value([3, 4]), recursive(3))
print(Box("b").pairs(2), Box(1).pairs(1))


# nested generic
def outer_nested_generic(n: int) -> str:

    def wrap[T](v: T) -> list[T]:
        return [v]

    return str(wrap(n)) + str(wrap("a"))


print(outer_nested_generic(1))


# ko1
def say(tag: str, v: int) -> int:
    print(tag)
    return v


def pick(a: int, *rest: int, last: int, scale: int = 2) -> list[int]:
    return [a * scale, *rest, last]


def keep[T](first: T, *rest: T, sep: str = ",", last: T) -> list[T]:
    print(sep)
    return [first, *rest, last]


def options(*names: str, upper: bool = False, **more: int) -> str:
    text = "+".join(names)
    return f"{(text.upper() if upper else text)} {more}"


def outer_ko1() -> None:

    def inner(a: int, *rest: int, last: int = 7) -> list[int]:
        out = [a, *rest]
        out.append(last)
        return out

    print(inner(1), inner(1, 2), inner(1, 2, 3, last=4), inner(last=1, a=2))


print(pick(1, 2, last=3), pick(1, last=3), pick(1, 2, 3, 4, scale=5, last=6))
print(pick(say("p", 1), say("q", 2), last=say("r", 3)))
print(pick(say("p", 1), say("q", 2), scale=say("s", 3), last=say("r", 3)))
print(keep("a", "b", last="c"), keep(1, last=2.5, sep=";"))
print(options("a", "b"), options("a", upper=True, n=1), options(upper=True))
xs = [4, 5]
print(pick(3, *xs, last=6))
outer_ko1()


# taking any sequence
def grow[T](xs: Sequence[T]) -> list[T]:
    def again(more: Sequence[T]) -> list[T]:
        return [m for m in more]

    return again(xs) + list(xs)


def summed(n: int) -> int:
    def add(xs: Sequence[int]) -> int:
        return sum(xs) + n

    return add([1]) + add((1, 2))


print(grow("ab"), grow((1, 2)), summed(3))


made: list[int] = []


def made_so_far() -> int:
    made.append(len(made))
    return len(made)


def default_by_call(times: int) -> list[int]:
    def numbered(v: int, start: int = made_so_far()) -> int:
        return v * 10 + start

    return [numbered(n) for n in range(times)]


print(default_by_call(3), default_by_call(2), made)


def cached_inside(k: int) -> list[str]:
    ran: list[str] = []

    @lru_cache(maxsize=2)
    def f(x: int, y: str = "d") -> str:
        ran.append(f"{x}{y}")
        return y * x

    f(1)
    f(2)
    f(1)
    f(3)
    f(1)
    f(2)

    @cache
    def fib(n: int) -> int:
        ran.append(str(n))
        return n if n < 2 else fib(n - 1) + fib(n - 2)

    @lru_cache
    def once() -> float:
        ran.append("once")
        return k / 2

    ran.append(str(once() + once() + fib(6)))
    return ran


print(cached_inside(3))
print(cached_inside(4))


def fin(x: int) -> int:
    @no_type_check
    def g(n: int) -> int:
        return n + x

    return g(1)


print(fin(2))


def keyed(x: float) -> float:
    @cache
    def h(a: float, *, b: int = 2) -> float:
        print("h", a, b)
        return a * b

    return h(x) + h(x, b=3) + h(1.5)


print(keyed(1.5))


def loudly(f: Callable[[int], int]) -> Callable[[int], int]:
    def run(n: int) -> int:
        print("n", n)
        return f(n)

    return run


def factorial_inside(k: int) -> int:
    @loudly
    def fact(n: int) -> int:
        return k if n < 1 else n * fact(n - 1)

    return fact(3)


print(factorial_inside(2))


class Listeners:
    def __init__(self) -> None:
        self.n = 0

    def add(self, f: Callable[[int], int]) -> Callable[[int], int]:
        self.n += 1
        return f


def registered_inside() -> int:
    app = Listeners()

    @app.add
    def f(x: int) -> int:
        return x

    return app.n + f(1)


print(registered_inside())
