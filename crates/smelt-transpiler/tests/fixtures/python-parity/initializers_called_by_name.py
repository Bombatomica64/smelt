"""`__init__` called by its name: a base's, one further above, and again on a finished instance."""

from dataclasses import dataclass


class AppError(Exception):
    def __init__(self, code: int) -> None:
        Exception.__init__(self, f"code {code}")
        self.code = code


class ClosedError(AppError):
    def __init__(self) -> None:
        AppError.__init__(self, 7)


@dataclass
class Box:
    width: int
    height: int = 1

    def grow(self) -> None:
        self.__init__(self.width + 1, self.height + 1)


class Stack[T]:
    def __init__(self, first: T) -> None:
        self.items = [first]


class Named[T](Stack[T]):
    def __init__(self, name: str, first: T) -> None:
        Stack.__init__(self, first)
        self.name = name


class Plain:
    def __init__(self) -> None:
        self.seen: list[str] = []


class Logged(Plain):
    def __init__(self, line: str) -> None:
        Plain.__init__(self)
        self.seen.append(line)

    def clear(self) -> None:
        Plain.__init__(self)


try:
    raise ClosedError
except AppError as error:
    print(error, error.code, error.args)
box = Box(2)
box.grow()
print(box)
stack = Named("s", 4)
stack.items.append(5)
print(stack.name, stack.items)
logged = Logged("x")
print(logged.seen)
logged.clear()
print(logged.seen)


class Titled:
    def __init__(self, name: str) -> None:
        self.name = name


class Dated:
    def __init__(self, age: int) -> None:
        self.age = age


class Record(Titled, Dated):
    def __init__(self, name: str, age: int) -> None:
        Titled.__init__(self, name)
        Dated.__init__(self, age)


class Entry(Record):
    pass


def show(one: Titled, two: Dated) -> str:
    return f"{one.name} {two.age}"


kid = Entry("c", 3)
print(show(kid, kid), show(Record("p", 4), Record("q", 5)))


class Counter:
    def __init__(self, start: int = 0) -> None:
        self.count = start

    def reset(self) -> None:
        self.__init__()


class Loud(Counter):
    def __init__(self, start: int = 5) -> None:
        Counter.__init__(self, start)
        self.start = start


class Base:
    def __init__(self, name: str) -> None:
        self.name = name


class Mixin(Base):
    def __init__(self, name: str, size: int) -> None:
        super().__init__(name)
        self.size = size


class Full(Mixin):
    def __init__(self, parts: list[str]) -> None:
        Mixin.__init__(self, parts[0], len(parts))
        self.parts = parts


class Skips(Mixin):
    def __init__(self) -> None:
        Base.__init__(self, "skips")
        self.size = -1


def describe(one: Base) -> str:
    return f"{type(one).__name__} {one.name}"


def size(one: Mixin) -> int:
    return one.size


items: list[Counter] = [Counter(3), Loud(7)]
for item in items:
    item.reset()
print([item.count for item in items])
full = Full(["a", "b"])
print(
    describe(full), size(full), describe(Skips()), size(Skips()), describe(Base("base"))
)
