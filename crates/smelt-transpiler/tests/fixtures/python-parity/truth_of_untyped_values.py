"""A value with no static type is true as its class says: by `__bool__`, else by
`__len__`, else always."""

from typing import Any


class Box:
    def __init__(self, full: bool) -> None:
        self.full = full

    def __bool__(self) -> bool:
        print("asked", self.full)
        return self.full


class Shelf:
    def __init__(self, count: int) -> None:
        self.count = count

    def __len__(self) -> int:
        return self.count


class Both:
    """`__bool__` is asked first."""

    def __bool__(self) -> bool:
        return True

    def __len__(self) -> int:
        return 0


class Below(Shelf):
    pass


class Plain:
    pass


class Hollow(Plain):
    def __bool__(self) -> bool:
        return False


class Raises:
    def __bool__(self) -> bool:
        raise RuntimeError("no truth")


class Odd:
    def __bool__(self) -> Any:
        return "yes"


class OddLength:
    def __init__(self, length: Any) -> None:
        self.length = length

    def __len__(self) -> Any:
        return self.length


def name_of(value: object) -> str:
    return "true" if value else "false"


def plain_truth(value: Plain) -> bool:
    return bool(value)


def negated[T](value: T) -> bool:
    return not value


def first_true(values: list[Any]) -> Any:
    found: Any = None
    for value in values:
        found = found or value
    return found


a: Any = Box(False)
b: Any = Shelf(0)
print(bool(a), bool(b), not a, 1 if b else 2, any([a, b]), all([a, b]))

for value in [Box(True), Shelf(2), Both(), Below(0), Below(1), Plain(), 0, 1, "", "x", None, 0.0, [], [0], {}, {1: 2}, ()]:
    print(name_of(value), negated(value))

count: Any = Shelf(3)
while count:
    count.count -= 1
    print("left", count.count)

print(type(first_true([Shelf(0), 0, Both(), Plain()])).__name__)
print(type(a and b).__name__, type(b or a).__name__)
print([type(value).__name__ for value in [a, b, Both()] if value])
print(len(list(filter(None, [b, count, Both()]))))

maybe: Any | None = b
if maybe:
    print("not here")
assert not maybe

for wrong in [Raises(), Odd(), OddLength(-1), OddLength("x"), OddLength(True), OddLength(0)]:
    try:
        print(name_of(wrong))
    except (RuntimeError, TypeError, ValueError) as error:
        print(type(error).__name__, error)

for wrong in [OddLength(-1), OddLength("x"), OddLength(4)]:
    held: Any = wrong
    try:
        print(len(held))
    except (TypeError, ValueError) as error:
        print(type(error).__name__, error)

print(plain_truth(Plain()), plain_truth(Hollow()), ["yes" if item else "no" for item in [Plain(), Hollow()]])
