# A union whose arms are narrower than the place it goes to: each arm becomes the
# wider type by its own parts, whichever way the value gets there.
from collections.abc import Callable, Iterator


class Animal:
    def __init__(self, name: str) -> None:
        self.name = name

    def __repr__(self) -> str:
        return f"{type(self).__name__}({self.name})"


class Dog(Animal):
    pass


class Cat(Animal):
    pass


type Narrow = tuple[int, int] | tuple[str, int]
type Wide = tuple[int | str, int]


class Holder:
    def __init__(self, held: Wide) -> None:
        self.held = held


table: dict[str, Wide] = {}


def show(value: Wide) -> None:
    print("given", value)


def returned(x: Narrow) -> Wide:
    return x


def yielded(x: Narrow, xs: list[Narrow]) -> Iterator[Wide]:
    yield x
    yield from xs


def asked(make: Callable[[], Wide]) -> Wide:
    return make()


def stored(x: Narrow, other: Wide) -> None:
    here: Wide = x
    show(x)
    pushed: list[Wide] = []
    pushed.append(x)
    named: dict[str, Wide] = {}
    named["a"] = x
    table["b"] = x
    holder = Holder(x)
    holder.held = x
    made: list[Wide] = [x]
    inner: tuple[Wide, int] = (x, 1)
    print(here, pushed, named, table, holder.held, made, inner)
    print(x in made, x == other, x != other, made.count(x))
    print(returned(x), list(yielded(x, [x])), asked(lambda: x))


stored((1, 1), (1, 1))
stored(("a", 2), (1, 1))


# The items of a loop are of several types.
def looped() -> None:
    xs: list[Wide] = []
    for k in [(1, 1), ("1", 2)]:
        xs.append(k)
    print(xs, xs[0] == (1, 1))


looped()


# Keys, with a `bool` that is an `int` and an absent part.
counted: dict[tuple[int | str, float | None], int] = {}
for key in [(1, 1.0), (True, 1.0), ("1", 1.0), (1, None), ("1", None), (0, -0.0), (False, 0.0)]:
    counted[key] = counted.get(key, 0) + 1
print(counted)


# In another union, in an optional, one level further down, as a class above.
def deeper(
    x: Narrow,
    nested: tuple[tuple[int, int], str] | tuple[tuple[str, int], str],
    pets: tuple[Dog, int] | tuple[Cat, int],
) -> None:
    maybe: Wide | None = x
    either: Wide | str = x
    inside: tuple[Wide, str] = nested
    above: tuple[Animal, int] = pets
    print(maybe, either, inside, above)


deeper((1, 1), ((1, 1), "x"), (Dog("d"), 1))
deeper(("a", 2), (("b", 2), "y"), (Cat("c"), 2))


# A `bool` is still that `bool` in the wider tuple, also when a `try` is around.
def flags(x: tuple[bool, int] | tuple[int, int]) -> None:
    kept: tuple[int, int] = x
    tried: tuple[int, int]
    try:
        tried = x
    finally:
        print("stored")
    print(kept, tried)


flags((True, 1))
flags((2, 1))
