"""A module variable that takes another instance is the new one from there on."""

from typing import Generic, TypeVar

T = TypeVar("T")


class Bag:
    def __init__(self, note: str) -> None:
        self.note = note


class Loud(Bag):
    def __init__(self, note: str) -> None:
        super().__init__(note.upper())


class Stack(Generic[T]):
    def __init__(self) -> None:
        self.items: list[T] = []

    def push(self, item: T) -> int:
        self.items.append(item)
        return len(self.items)


item = Bag("first")
for turn in range(2):
    print(item.note)
    item = Bag("later")
print(item.note)
other = Bag("one")
kept = other
print(other.note)
other = Bag("two")
print(other.note, kept.note, kept is other)
if other.note:
    other = Bag("three")


def show() -> None:
    print(other.note, item.note)


show()
shared = Bag("mine")


def swap(text: str) -> Bag:
    global shared
    before = shared
    shared = Bag(text)
    return before


print(swap("yours").note, shared.note)
print(swap("theirs").note, shared.note)

wide = Bag("plain")


def tell() -> str:
    return type(wide).__name__ + " " + wide.note


print(tell())
wide = Loud("plain")
print(tell())

stack: Stack[int] = Stack()
stack.push(1)
print(stack.push(2))
stack = Stack()
print(stack.push(3), stack.items)

last = Bag("open")


def state() -> str:
    return "none" if last is None else last.note


print(state(), last.note)
last = None
print(state())
last = Bag("again")
print(state(), last.note)

for entry in [Bag("a"), Bag("b")]:
    print(entry.note)
entry = Bag("c")
print(entry.note)
with_error = Bag("before")
try:
    with_error = Bag("inside")
    raise ValueError(with_error.note)
except ValueError as error:
    print(error, with_error.note)


def local() -> str:
    item = Bag("local")
    return item.note


print(local(), item.note)
