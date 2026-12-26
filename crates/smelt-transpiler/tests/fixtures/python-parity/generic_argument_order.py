"""What a partial and the arguments of a generic call hold, and in which order.

A variable named in a `partial` is read when the partial is made, and every
argument is evaluated once, in the order written.
"""

from collections.abc import Callable
from functools import partial


def add(a: int, b: int) -> int:
    return a + b


def mul(a: int, b: int) -> int:
    return a * b


op: Callable[[int, int], int] = add
held: Callable[[int], int] = partial(op, 3)
op = mul
print(held(4))

stored = partial(op, 3)
again: Callable[[int], int] = stored
op = add
print(stored(4), again(4))


def local() -> None:
    f: Callable[[int, int], int] = add
    g: Callable[[int], int] = partial(f, 10)
    p = partial(f, 10)
    h: Callable[[int], int] = p
    f = mul
    print(g(5), p(5), h(5))


def apply[T](f: Callable[[T], T], v: T) -> T:
    return f(v)


def swap(v: int) -> int:
    global op
    op = mul
    return v


local()
op = add
print(apply(partial(op, 7), swap(2)))
op = add
print(apply(partial(partial(op), 7), swap(2)))


def call[T, R](g: Callable[[T], R], v: T) -> R:
    return g(v)


y = 1


def digits(a: int, k: int) -> int:
    return a * 10 + k


def nine() -> int:
    global y
    y = 9
    return 5


print(partial(digits, k=y)(nine()))
y = 1
print(partial(digits, y)(nine()))


y = 1
print(call(partial(digits, k=y), nine()))


def pair_of[T](v: T, *, k: T) -> list[T]:
    return [v, k]


y = 1
print(partial(pair_of, k=y)(nine()))
print(partial(digits, k=y)(3), partial(digits, k=y)(a=3))


def show(v: int, *, k: int) -> int:
    print("show", v, k)
    return k


def say(tag: str, v: int) -> int:
    print(tag)
    return v


print(
    partial(show, say("bound", 1), k=say("held", 2))(),
    partial(show, k=say("lost", 2))(say("v", 3), k=say("kept", 4)),
)


t = (1, 2)


def moved() -> int:
    global t
    t = (8, 9)
    return 3


def three[T](a: T, b: T, c: T) -> list[T]:
    return [a, b, c]


print(three(*t, moved()))
t = (1, 2)
print(three(*t, c=moved()))
flag: int | None = 3


def forget(v: int) -> int:
    global flag
    flag = None
    return v


def many[T](*xs: T) -> list[T]:
    return list(xs)


def named[T](**kw: T) -> dict[str, T]:
    return kw


print(many(say("a", 1), say("b", 2)), named(x=say("x", 1), y=say("y", 2)))
if flag is not None:
    print(many(flag, forget(1)), flag)
flag = 4
if flag is not None:
    print(named(a=forget(1), b=2), flag)


class Box:
    def __init__(self, tag: str) -> None:
        self.tag = tag

    def put(self, v: int) -> None:
        print(self.tag, v)


def make(tag: str) -> Box:
    print("make", tag)
    return Box(tag)


def each[T](xs: list[T], f: Callable[[T], None]) -> None:
    print("each")
    for x in xs:
        f(x)


each(xs=[say("first", 1), 2], f=make("box").put)
each(f=make("again").put, xs=[say("second", 3)])
