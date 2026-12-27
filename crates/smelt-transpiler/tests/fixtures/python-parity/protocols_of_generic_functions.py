"""Functions generic on their own, held as a protocol: each call at a type of its own."""

from __future__ import annotations

from typing import Protocol, TypeVar

T = TypeVar("T")
A_contra = TypeVar("A_contra", contravariant=True)


class Same(Protocol):
    """Gives back a value of the type it was given."""

    def __call__(self, value: T) -> T: ...


class Tagged[K](Protocol):
    def __call__[V](self, key: K, value: V, /) -> V | None: ...


class Legacy(Protocol[A_contra]):
    def __call__(self, key: A_contra, value: T) -> T: ...


def quiet(value: T) -> T:
    return value


def loud[V](value: V) -> V:
    print("loud", value)
    return value


def pick(is_loud: bool) -> Same:
    return loud if is_loud else quiet


def twice(same: Same, n: int) -> int:
    return same(same(n)) + 1


def unless(key: int, value: T) -> T | None:
    return None if key == 0 else value


def tagged(first: bool) -> Tagged[int] | None:
    if first:
        return unless
    return None


class Counting:
    def __init__(self) -> None:
        self.calls = 0

    def __call__(self, value: T) -> T:
        self.calls += 1
        return value


class Uses:
    def __init__(self, same: Same = quiet) -> None:
        self.same = same

    def both(self, a: str, b: int) -> tuple[str, int]:
        return self.same(a), self.same(b)


def keyed(key: str, value: T) -> T:
    print(key)
    return value


same = pick(True)
print(same(1) + 1, same("a").upper(), same([1, 2])[0])
print(twice(pick(False), 3), twice(loud, 4), twice(lambda value: value, 5))
found = tagged(True)
if found is not None:
    print(found(0, "x"), found(1, "y"), found(2, 5))
print(tagged(False) is None)
counting = Counting()
print(Uses(counting).both("a", 1), Uses().both("b", 2), counting.calls)
steps: list[Same] = [loud, quiet, counting]
print([step(2.5) for step in steps], counting.calls)
legacy: Legacy[str] = keyed
print(legacy("k", 3) * 2)
xs = [1]
same(xs).append(2)
print(xs)
