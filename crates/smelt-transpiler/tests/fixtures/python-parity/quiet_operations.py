# Operations that run no code of the program, each on a value of no known type or of a
# class whose every method changes `o`. The test `quiet_operations.rs` asks that each
# such operation is here.
import random
from functools import wraps
from typing import Any, Iterator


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


def raised(value: object) -> Exception:
    return ValueError(value)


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
pair(o.n, ValueError(u))
pair(o.n, ValueError(a).args)
pair(o.n, raised(a).args)
pair(o.n, type(raised(a)).__name__)
pair(o.n, raised(a).__context__)
pair(o.n, isinstance(raised(a), ValueError))
pair(o.n, steps())
