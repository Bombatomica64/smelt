from __future__ import annotations

from typing import Generic, Self, TypeVar

T = TypeVar("T")


class Builder:
    def __init__(self) -> None:
        self.parts: list[str] = []

    def add(self, part: str) -> Self:
        self.parts.append(part)
        return self

    def maybe(self, flag: bool) -> Self | None:
        return self if flag else None

    @classmethod
    def make(cls) -> Self:
        return cls()

    def twin(self) -> Self:
        return self.add("twin")

    def text(self) -> str:
        return "-".join(self.parts)

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *args: object) -> None:
        print("exit", self.text())


class Loud(Builder):
    def add(self, part: str) -> Self:
        super().add(part.upper())
        return self

    def shout(self) -> str:
        return self.text() + "!"


class Louder(Loud):
    def add(self, part: str) -> Self:
        return super().add(part + part)

    def more(self) -> int:
        return len(self.parts)


class Stack(Generic[T]):
    def __init__(self) -> None:
        self.items: list[T] = []

    def push(self, item: T) -> Self:
        self.items.append(item)
        return self


class Counted(Stack[T]):
    def size(self) -> int:
        return len(self.items)


class Ints(Stack[int]):
    def total(self) -> int:
        return sum(self.items)


def fill(b: Builder) -> str:
    return b.add("x").twin().text()


print(Loud().add("a").add("b").shout())
print(Louder().add("a").add("b").more(), Louder().add("q").shout())


def seek(flag: bool) -> None:
    found = Loud().maybe(flag)
    if found is not None:
        print(found.add("z").shout())
    else:
        print("nothing")


seek(True)
seek(False)
print(Loud().maybe(False) is None)
print(Loud.make().add("m").shout(), Louder.make().more())
print(fill(Builder()), fill(Loud()), fill(Louder()))
with Loud() as loud:
    loud.add("in")
    print(loud.shout())
print(Ints().push(3).push(4).total(), Counted[str]().push("a").size())
same = Loud()
print(same.add("i") is same, same.twin().twin().shout())
