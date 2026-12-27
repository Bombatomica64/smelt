"""Classes below a dataclass that writes its `__init__`."""

from dataclasses import dataclass, field


# A dataclass below one that writes its own `__init__` gets a new one.
@dataclass
class Base:
    name: str
    tags: list[str] = field(default_factory=list)

    def __init__(self, name: str) -> None:
        print("Base init")
        self.name = name.upper()
        self.tags = ["base"]

    def show(self) -> str:
        return f"{self.name} {self.tags}"


@dataclass
class Child(Base):
    size: int = 1

    def __post_init__(self) -> None:
        print("Child post", self.size)


@dataclass
class Own(Base):
    size: int = 1

    def __init__(self, size: int) -> None:
        super().__init__("own")
        self.size = size


class Plain(Base):
    pass


class PlainBelow(Child):
    def show(self) -> str:
        return "below " + super().show()


print(Base("b"), Base("b").show())
print(Child("c"), Child("c", ["t"], 4).show(), Child(name="k", size=2))
print(Own(3), Own(3) == Own(3), Own(3).show())
print(Plain("p"), PlainBelow("q", size=9), PlainBelow("q").show())
print(Child("c") == Child("c"), Child("c") == Child("c", ["x"]))
items: list[Base] = [Base("b"), Child("c"), Own(2), Plain("p")]
for item in items:
    print(item, item.show())


def made() -> list[int]:
    print("made")
    return [1]


# A factory runs for the constructor the class gets, not for its own.
@dataclass
class Filled:
    items: list[int] = field(default_factory=made)
    n: int = field(default=2)

    def __init__(self, items: list[int] | None = None) -> None:
        self.items = items or made()


@dataclass
class Got(Filled):
    m: int = 3


print(Filled(), Filled([5]), Filled().n)
print(Got(), Got([7]), Got(n=8).items)
first = Got()
second = Got()
first.items.append(4)
print(first.items, second.items, first == second)


# The post init of a base that is not called, and one that is.
@dataclass
class Post(Filled):
    def __post_init__(self) -> None:
        self.items.append(0)
        print("post", self.items)


@dataclass
class PostOwn(Post):
    def __init__(self) -> None:
        self.items = [9]
        self.n = 1


print(Post(), PostOwn())


# A member given anew keeps its place.
@dataclass
class First:
    a: int
    b: int = 2


@dataclass
class Again(First):
    c: int = 3
    a: int = 9


print(Again(), Again(1, 5, 6), First(4))
