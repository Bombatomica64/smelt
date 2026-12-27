from typing import Generic, TypeVar

T = TypeVar("T")


class Stack(Generic[T]):
    def __init__(self, item: T) -> None:
        self.item = item


class Ints(Stack[int]):
    def __repr__(self) -> str:
        return f"Ints({self.item})"


class Pair[A, B](Stack[A]):
    def __init__(self, item: A, other: B) -> None:
        super().__init__(item)
        self.other = other

    def __repr__(self) -> str:
        return f"Pair({self.item}, {self.other})"


class Dog:
    def __init__(self, name: str) -> None:
        self.name = name


class Kennel[D: Dog](Stack[D]):
    def label(self) -> str:
        return self.item.name


one: Stack[int] = Ints(3)
print(one)
several: list[Stack[int]] = [Ints(1), Ints(2), Pair(5, "x")]
print(several)
kennel: Kennel[Dog] = Kennel(Dog("rex"))
base: Stack[Dog] = kennel
print(kennel.label(), base.item.name)
held: list[object] = [one, several[2], kennel]
print(held[:2], len(held), isinstance(held[2], Stack), isinstance(held[2], Kennel))


class Pup(Dog):
    pass


class Shelf[V]:
    """Its methods are overridden by a subclass that asks more of the item."""

    def __init__(self) -> None:
        self.items: list[V] = []

    def put(self, item: V, copies: int) -> V:
        self.items.extend([item] * copies)
        return item

    def top(self) -> V:
        return self.items[-1]

    def all(self) -> list[V]:
        return self.items


class Cage[D: Dog](Shelf[D]):
    def put(self, item: D, copies: int) -> D:
        print("  in the cage:", item.name)
        return super().put(item, copies + 1)

    def top(self) -> D:
        print("  top of the cage:", self.items[-1].name)
        return self.items[0]

    def all(self) -> list[D]:
        return self.items[1:]


class Tagged[D: Dog, N](Shelf[D]):
    def __init__(self, tag: N) -> None:
        super().__init__()
        self.tag = tag

    def top(self) -> D:
        print("  tagged", self.tag)
        return self.items[-1]


def last[V](shelf: Shelf[V], item: V) -> V:
    shelf.put(item, 1)
    print(len(shelf.all()))
    return shelf.top()


pups: Cage[Pup] = Cage()
print(last(pups, Pup("ann")).name, last(pups, Pup("bob")).name)
dogs: Cage[Dog] = Cage()
print(last(dogs, Dog("carl")).name)
plain: Shelf[int] = Shelf()
print(last(plain, 4), last(plain, 5))
tagged: Tagged[Pup, int] = Tagged(3)
print(last(tagged, Pup("dan")).name)
shelves: list[Shelf[Pup]] = [pups, tagged, Shelf[Pup]()]
for shelf in shelves:
    shelf.put(Pup("eve"), 1)
    print(shelf.top().name)


class Doubled[U](Shelf[list[U]]):
    def top(self) -> list[U]:
        return self.items[-1] + self.items[-1]


class Plain:
    def word(self, times: int) -> str:
        return "plain" * times


class Held[T](Plain):
    """`Plain` says nothing of its parameter."""

    def __init__(self, item: T) -> None:
        self.item = item

    def word(self, times: int) -> str:
        return f"held {self.item} {times}"


def said(plain: Plain) -> str:
    return plain.word(2)


doubled: Doubled[int] = Doubled()
print(last(doubled, [1, 2]))
plains: list[Plain] = [Plain(), Held(3), Held("t")]
print([plain.word(1) for plain in plains], said(Held(2.5)), said(Plain()))
