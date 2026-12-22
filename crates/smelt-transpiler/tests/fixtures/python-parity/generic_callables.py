"""A type parameter's binding reaches every occurrence of it, callables included."""

from typing import Callable, Iterator, TypeAlias, TypeVar

T = TypeVar("T")
U = TypeVar("U")
V = TypeVar("V")
Text = TypeVar("Text", int, str)

Pred = Callable[[T], bool]
Step: TypeAlias = Callable[[T], T]
type Mapper[A, B] = Callable[[A], B]
IntPred = Pred[int]


def check(value: T, pred: Callable[[T], bool]) -> bool:
    return pred(value)


def check_int(value: int, pred: Callable[[int], bool]) -> bool:
    return pred(value)


def positive(n: int) -> bool:
    return n > 0


def short(text: str) -> bool:
    return len(text) < 3


# The generic function, its concrete twin, and a second instantiation.
print(check(2, positive), check(-2, positive), check_int(2, positive))
print(check("abcd", short), check("ab", short))
print(check(pred=positive, value=7))


def twice(value: T, step: Callable[[T], T]) -> T:
    return step(step(value))


def increment(n: int) -> int:
    return n + 1


def shout(text: str) -> str:
    return text + "!"


# A callback that returns `T`: the results are an `int` and a `str`.
print(twice(2, increment) + 1, twice("a", shout).upper())


def apply(function: Callable[[T], U], value: T) -> U:
    return function(value)


def size(text: str) -> int:
    return len(text)


def half(n: int) -> float:
    return n * 0.5


print(apply(size, "abc") + 1, apply(half, 3))


def same(value: T) -> T:
    return value


def same_v(value: V) -> V:
    return value


# A generic callback has a type parameter of its own, spelled like the
# callee's or not, and takes the types it is called with.
print(twice(5, same), twice("s", same_v), apply(same, 2) + 1, apply(same, "t").upper())


def compose(inner: Callable[[T], U], then: Callable[[U], V], value: T) -> V:
    return then(inner(value))


print(compose(size, half, "abc"), compose(same, size, "ab"), compose(size, same, "abcd"))


def outer(value: T, label: str, pred: Callable[[T], bool]) -> bool:
    # `check` binds its `T` to `str`, then to this function's own `T`.
    return check(label, short) and check(value, pred) and check(twice(value, same), pred)


print(outer(2, "ab", positive), outer(2, "abc", positive), outer("x", "y", short))


def by_alias(value: T, pred: Pred[T], step: Step[T]) -> bool:
    return pred(step(value))


def by_declared_alias(value: T, mapper: Mapper[T, U]) -> U:
    return mapper(value)


def by_int_alias(pred: IntPred) -> bool:
    return pred(3)


print(by_alias(0, positive, increment), by_alias("ab", short, shout))
print(by_declared_alias("four", size), by_int_alias(positive))


def quoted(value: "T", pred: "Callable[[T], bool]") -> bool:
    return pred(value)


def declared[Item](value: Item, pred: Callable[[Item], bool]) -> bool:
    return pred(value)


print(quoted(1, positive), declared("abc", short))


def constrained(value: Text, show: Callable[[Text], str]) -> str:
    return show(value)


def show_int(n: int) -> str:
    return f"<{n}>"


print(constrained(1, show_int), constrained("a", shout))


def picky(n: int) -> bool:
    if n < 0:
        raise ValueError(f"negative: {n}")
    return n > 1


# What the callback raises leaves through the generic function.
try:
    print(check(2, picky))
    print(check(-1, picky))
except ValueError as error:
    print("caught", error)


def scan(items: list[T], pred: Callable[[T], bool], limit: int = 2) -> list[T]:
    kept: list[T] = []
    for item in items:
        if pred(item) and len(kept) < limit:
            kept.append(item)
    return kept


def last(items: list[T], default: T | None = None) -> T | None:
    return items[-1] if len(items) > 0 else default


def over(n: int, floor: int = 5) -> bool:
    return n > floor


# Defaults of the generic function, and of the callback it is given.
print(scan([1, -1, 2, 3], positive), scan([1, 2, 3], positive, 1), scan([1, 2, 3], positive, limit=3))
print(scan(items=["abc", "d"], pred=short), last([1, 2]), last(["a"], "b"))
print(check(5, over), check(6, over), sorted([3, 1, 2], key=same))


def mapped(function: Callable[[T], U], *values: T) -> list[U]:
    return [function(value) for value in values]


def total(values: Iterator[T], weigh: Callable[[T], int]) -> int:
    result = 0
    for value in values:
        result += weigh(value)
    return result


def words() -> Iterator[str]:
    yield "a"
    yield "bcd"


print(mapped(size, "a", "bcd"), total(words(), size))


class Animal:
    def name(self) -> str:
        return "animal"


class Dog(Animal):
    def name(self) -> str:
        return "dog"


def both(left: T, right: T, describe: Callable[[T], str]) -> str:
    return describe(left) + "+" + describe(right)


def name_of(animal: Animal) -> str:
    return animal.name()


# `T` is the type both arguments have: the base class, in either order.
print(both(Dog(), Animal(), name_of), both(Animal(), Dog(), name_of))


def either(value: T | None, other: T) -> T:
    return other if value is None else value


print(either(None, 3) + 1, either(4, 3))


def first(items: list[T]) -> T:
    return items[0]


print(first([3, 4]) + 1, first(["a"]).upper())
try:
    empty: list[int] = []
    print(first(empty))
except IndexError as error:
    print("IndexError", error)


def text(value: int | float) -> bool:
    print("text", value)
    return value > 2.75


def same(value: T) -> T:
    return value


def swap(left: T, right: T) -> tuple[T, T]:
    return (right, left)


def numbers(x: int | float) -> None:
    # `T` is `int | float`: each value stays the int or the float it is.
    print(check(x, text), twice(x, same), apply(same, x), swap(x, 7), swap(7, x))


numbers(2.5)
numbers(3.0)
numbers(4)
