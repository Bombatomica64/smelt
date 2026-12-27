from dataclasses import dataclass
from typing import Callable, Generic, ParamSpec, TypeVar


class Times:
    def __init__(self, n: int) -> None:
        self.n = n

    def __call__(self, f: Callable[[int], int]) -> Callable[[int], int]:
        def inner(x: int) -> int:
            return f(x) * self.n

        return inner


@Times(3)
def inc(x: int) -> int:
    return x + 1


twice = Times(2)


@twice
def dec(x: int) -> int:
    return x - 1


print(inc(1), dec(5))


class Lazy[S, R]:
    def __init__(self, f: Callable[[S], R]) -> None:
        self.f = f
        self.done: dict[int, R] = {}

    def of(self, s: S) -> R:
        k = len(str(s))
        if k not in self.done:
            print("compute")
            self.done[k] = self.f(s)
        return self.done[k]


@Lazy
def area(p: tuple[int, int]) -> int:
    return p[0] * p[1]


q = (2, 3)
print(area.of(q), area.of(q))


class Counted[**P, R]:
    def __init__(self, f: Callable[P, R]) -> None:
        self.f = f
        self.calls = 0

    def __call__(self, *args: P.args, **kwargs: P.kwargs) -> R:
        self.calls += 1
        return self.f(*args, **kwargs)


@Counted
def add(a: int, b: int) -> int:
    return a + b


def use() -> int:
    return add(5, 6)


print(add(1, 2), add(3, 4), use(), add.calls)


class Once:
    def __init__(self, f: Callable[[int], int]) -> None:
        self.f = f
        self.seen: list[int] = []

    def __call__(self, n: int) -> int:
        self.seen.append(n)
        return self.f(n)


@Once
def dbl(n: int) -> int:
    return n * 2


print(dbl(4), dbl.seen)


class Box[R]:
    def __init__(self, f: Callable[[int], R], tag: str) -> None:
        self.f = f
        self.tag = tag

    def get(self, n: int) -> R:
        print(self.tag)
        return self.f(n)


def boxed[R](tag: str) -> Callable[[Callable[[int], R]], Box[R]]:
    def deco(f: Callable[[int], R]) -> Box[R]:
        return Box(f, tag)

    return deco


def box[R](f: Callable[[int], R]) -> Box[R]:
    return Box(f, "plain")


@boxed("t")
def name(n: int) -> str:
    return "n" * n


@box
def half(n: int) -> float:
    return n / 2


def use_fnret() -> str:
    return name.get(2)


print(name.get(3), use_fnret(), half.get(3), name.tag)


class Memo:
    def __init__(self, f: Callable[[int], int]) -> None:
        self.f = f
        self.seen: dict[int, int] = {}
        self.runs = 0

    def __call__(self, n: int) -> int:
        if n not in self.seen:
            self.runs += 1
            self.seen[n] = self.f(n)
        return self.seen[n]


@Memo
def fib(n: int) -> int:
    return n if n < 2 else fib(n - 1) + fib(n - 2)


def report() -> str:
    return f"{fib(20)} in {fib.runs}"


print(report(), fib.seen[10])


@Memo
def even(n: int) -> int:
    return 1 if n == 0 else odd(n - 1)


@Memo
def odd(n: int) -> int:
    return 0 if n == 0 else even(n - 1)


print(even(10), odd.runs)

P = ParamSpec("P")
R = TypeVar("R")
T = TypeVar("T")


class Named(Generic[P, R]):
    def __init__(self, f: Callable[P, R]) -> None:
        self.f = f
        self.name = "named"

    def __call__(self, *args: P.args, **kwargs: P.kwargs) -> R:
        print("call", self.name)
        return self.f(*args, **kwargs)


def twice_stack(f: Callable[[int], int]) -> Callable[[int], int]:
    def g(n: int) -> int:
        return f(f(n))

    return g


@Named
@twice_stack
def inc_stack(n: int) -> int:
    return n + 1


print(inc_stack(1), inc_stack.name)


@twice_stack
@Named
def dec_stack(n: int) -> int:
    return n - 1


print(dec_stack(1))


@dataclass
class Route:
    handler: Callable[[str], str]
    hits: int = 0

    def go(self, s: str) -> str:
        self.hits += 1
        return self.handler(s)


@Route
def hello(s: str) -> str:
    """Greets."""
    return "hello " + s


print(hello.go("x"), hello.go("y"), hello.hits)


class Bus(Generic[T]):
    def __init__(self) -> None:
        self.fs: list[Callable[[T], None]] = []

    def on(self, f: Callable[[T], None]) -> Callable[[T], None]:
        self.fs.append(f)
        return f

    def tagged(
        self, tag: T
    ) -> Callable[[Callable[[T], R]], Callable[[T], tuple[T, R]]]:
        def deco(f: Callable[[T], R]) -> Callable[[T], tuple[T, R]]:
            def run(x: T) -> tuple[T, R]:
                return (tag, f(x))

            return run

        return deco

    def fire(self, x: T) -> None:
        for f in self.fs:
            f(x)


class Loud(Bus[str]):
    @property
    def size(self) -> int:
        return len(self.fs)


bus = Loud()
nums: Bus[int] = Bus()


@bus.on
def a(s: str) -> None:
    print("a", s)


@bus.on
@bus.on
def b(s: str) -> None:
    print("b", s)


@nums.tagged(7)
def half_stack(n: int) -> float:
    return n / 2


bus.fire("go")
print(bus.size, half_stack(5))


class Counted_tj1[**P, R]:
    def __init__(self, f: Callable[P, R]) -> None:
        self.f = f
        self.calls = 0

    def __call__(self, *args: P.args, **kwargs: P.kwargs) -> R:
        self.calls += 1
        return self.f(*args, **kwargs)

    def twice(self, k: int, *args: P.args, **kwargs: P.kwargs) -> list[R]:
        return [self.f(*args, **kwargs) for _ in range(k)]


@Counted_tj1
def join(a: str, b: str = "-", c: int = 1) -> str:
    return (a + b) * c


def use_tj1() -> str:
    return join(b="u", a="v") + join("p", c=2)


print(join("a"), join(a="x", c=3), join("q", b="r"), use_tj1(), join.calls)
print(join.twice(2, "t", c=2), join.twice(2, a="t"))
