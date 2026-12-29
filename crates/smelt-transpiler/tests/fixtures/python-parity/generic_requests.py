from collections.abc import Callable, Iterable
from dataclasses import dataclass
from typing import Any


@dataclass
class Parcel:
    id: int
    weight: int


@dataclass
class Ticket:
    code: str
    seat: int


type Goods = Parcel
trace: list[str] = []


def empty[V]() -> list[V]:
    return []


def limited[V](n: int) -> Callable[[V], list[V]]:
    kept: list[V] = []

    def step(value: V) -> list[V]:
        if len(kept) < n:
            kept.append(value)
        return kept

    return step


def same[T](value: T) -> T:
    return value


def twice[T](value: T, step: Callable[[T], T]) -> T:
    return step(step(value))


def gather[V](*parts: Iterable[V] | None) -> list[V]:
    out: list[V] = []
    for part in parts:
        if part is not None:
            out.extend(part)
    return out


def through[W](items: list[W]) -> list[W]:
    return gather(items, None, items)


def swap[A, B](a: A, b: B, n: int) -> str:
    return f"{a}|{b}" if n == 0 else swap(b, a, n - 1)


def nest[T](value: T, depth: int) -> int:
    return 0 if depth == 0 else 1 + nest([value], depth - 1)


def evens[T](items: list[T], at: int = 0) -> list[T]:
    trace.append(f"even {at}")
    return [] if at >= len(items) else [items[at], *odds(items, at + 1)]


def odds[T](items: list[T], at: int) -> list[T]:
    trace.append(f"odd {at}")
    return [] if at >= len(items) else evens(items, at + 1)


def outer[T](item: T) -> tuple[list[str], list[T]]:
    def inner[T](held: T) -> list[T]:  # ty: ignore[shadowed-type-variable]
        return [held]

    return inner("s"), inner(item)


def checked[T](item: T, holds: Callable[[T], bool] | None = None) -> T:
    if holds is not None and not holds(item):
        raise LookupError("refused")
    return item


def largest[T](items: list[T], measure: Callable[[T], int]) -> T | None:
    best: T | None = None
    for item in items:
        if best is None or measure(item) > measure(best):
            best = item
    return best


parcels: Callable[[Parcel], list[Parcel]] = limited(1)
goods: Callable[[Goods], list[Goods]] = limited(2)
tickets: Callable[[Ticket], list[Ticket]] = limited(1)
first = Parcel(1, 4)
ticket = Ticket("a", 9)
parcels(first)[0].weight = 40
print(first.weight, len(parcels(Parcel(2, 5))), len(goods(first)), tickets(ticket)[0].seat)
none: list[Ticket] = empty()
print(len(none), twice(first, same) is first, twice(2, same) + 1)
print([p.weight for p in through([first])], len(through([ticket])), swap(1, "x", 3))
print(nest(5, 3), nest("a", 2))
print(evens([first, Parcel(3, 1), first])[1] is first, evens([ticket])[0].code, evens(["a", "b"]), trace)
texts, held = outer(first)
held[0].weight = 41
print(texts, first.weight, outer(ticket)[1][0] is ticket)
print(checked(first) is first, checked(ticket, lambda t: t.seat == 9).code, checked(3, lambda n: n > 2) + 1)
try:
    checked(first, lambda p: p.weight < 0)
except LookupError as error:
    print(type(error).__name__, error)
print(largest([first, Parcel(3, 99)], lambda p: p.weight), largest(["aa", "b"], len), largest(none, lambda t: t.seat))
wild: Any = {"id": 7}
print(same(wild) is wild, twice(wild, same) is wild, len(limited(1)(wild)), evens([wild])[0] is wild)
