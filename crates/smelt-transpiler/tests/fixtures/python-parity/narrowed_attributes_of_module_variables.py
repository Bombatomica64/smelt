"""What a test or a store proves about an attribute of a module variable."""


class Node:
    def __init__(self, value: int) -> None:
        self.value = value
        self.next: Node | None = None
        self.tags: list[str] | None = None


head = Node(1)
head.next = Node(2)
print(head.next.value)
if head.tags is None:
    head.tags = []
head.tags.append("x")
print(head.tags, len(head.tags))
last: Node | None = head.next
if last is not None and last.next is None:
    last.next = Node(3)
    print(last.next.value)
for i in range(2):
    if head.next is not None:
        print(head.next.value)
        head.next = head.next.next
print(head.next is None)


def clear() -> None:
    head.tags = None


def count() -> int:
    if head.tags is None:
        return 0
    return len(head.tags)


print(count())
clear()
print(count(), head.tags)


class Tally:
    def __init__(self) -> None:
        self.label = None

    def reset(self) -> None:
        self.label = "reset"

    def show(self) -> None:
        if self.label is not None:
            print(self.label.upper())


t = Tally()
t.reset()
t.show()
if t.label is not None:
    print(t.label.upper())


# None in an attribute that may also be missing is a value like any other.
class Bag:
    note: str | None


def inside() -> None:
    own = Bag()
    own.note = None
    print(own.note, own.note is None)
    own.note = "a"
    print(own.note.upper())


inside()
bag = Bag()
bag.note = None
print(bag.note, bag.note is None)
bag.note = "b"
print(bag.note.upper())


# The variable takes another value while the loop runs.
item = Bag()
item.note = "first"
for turn in range(2):
    print(item.note)
    item = Bag()
    item.note = None
