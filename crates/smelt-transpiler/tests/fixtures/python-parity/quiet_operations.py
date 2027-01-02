# Operations that run no code of the program, each on a value of no known type or of a
# class whose every method changes `o`. The test `quiet_operations.rs` asks that each
# such operation is here.
import random
from functools import wraps
from typing import Any, Callable, Generator, Iterator


class Box:
    def __init__(self) -> None:
        self.n = 1


o = Box()


class Loud:
    def __len__(self) -> int:
        o.n += 1
        return 2

    def __iter__(self) -> Iterator[int]:
        o.n += 1
        return iter([1, 2])

    def __eq__(self, other: object) -> bool:
        o.n += 1
        return True

    def __hash__(self) -> int:
        o.n += 1
        return 1

    def __bool__(self) -> bool:
        o.n += 1
        return True

    def __str__(self) -> str:
        o.n += 1
        return "u"

    def __repr__(self) -> str:
        o.n += 1
        return "u"


def pair(a: int, b: object) -> None:
    print(a, o.n)


u = Loud()
a: Any = u
items = [u, u]
loose: list[Any] = [a, a]
both = (u, 1, u)


def bare() -> Exception:
    return ValueError()


class Own(Exception):
    def __init__(self, held: Loud) -> None:
        super().__init__("own")
        self.held = held


def named(function: Callable[[Loud], Loud]) -> Callable[[Loud], Loud]:
    @wraps(function)
    def inner(value: Loud) -> Loud:
        return value

    return inner


def same(value: Loud) -> Loud:
    return value


def bounded[A: Loud](value: A) -> None:
    pair(o.n, same(value))


def told() -> Generator[Loud, Any, None]:
    yield u
    yield u


def steps() -> Iterator[Loud]:
    yield u


pair(o.n, items * 2)
pair(o.n, loose * 2)
pair(o.n, items[:1])
pair(o.n, items[::2])
pair(o.n, list(reversed(items)))
pair(o.n, list(enumerate(items)))
pair(o.n, list(zip(items, loose)))
pair(o.n, random.choice(items))
pair(o.n, items[0])
pair(o.n, loose[1])
pair(o.n, both[0])
pair(o.n, both[1:])
pair(o.n, type(a).__name__)
pair(o.n, isinstance(a, Loud))
pair(o.n, isinstance(a, str))
print(o.n, bare().args)
pair(o.n, type(bare()).__name__)
pair(o.n, bare().__context__)
pair(o.n, isinstance(bare(), ValueError))
pair(o.n, steps())
pair(o.n, named(same))
bounded(u)
pair(o.n, list((u, u)))
either: int | Loud = u if o.n > 0 else 1
pair(o.n, isinstance(either, int))
going = told()
next(going)
pair(o.n, going.send(a))
typed: Loud = a
pair(o.n, typed)
loose[0] = typed
pair(o.n, loose)
try:
    raise Own(u)
except Own as error:
    pair(o.n, error.held)
    pair(o.n, issubclass(type(error), ValueError))
    pair(o.n, type(error))
    kind = type(error)
    pair(o.n, kind.__name__)
except Exception as other:
    pair(o.n, other)
try:
    raise StopIteration(1)
except StopIteration as stop:
    print(o.n, stop.value)
