class Node:
    def __init__(self, value: int) -> None:
        self.value = value
        self.next: Node | None = None


class Cache:
    total: int | None
    names: dict[str, int] | None

    def __init__(self) -> None:
        self.total = None
        self.names = None

    def compute(self) -> int:
        if self.total is None:
            self.total = len("abc")
        return self.total + 1

    def drop(self) -> None:
        self.total = None
        self.names = None

    def twice(self) -> int:
        if self.total is None:
            return 0
        self.drop()
        return self.total * 2

    def look(self) -> int:
        if self.names is None:
            self.names = {"a": 1}
        self.drop()
        return self.names["a"]

    def loop(self) -> int:
        self.total = 5
        seen = 0
        for step in range(3):
            seen += self.total
            if step == 1:
                self.drop()
        return seen

    def shown(self) -> str:
        self.total = 5
        self.drop()
        return f"{self.total} {self.total is None} {self.total == 5}"

    def either(self) -> int:
        if self.total is not None and self.dropped() and self.total > 1:
            return 1
        return 2

    def dropped(self) -> bool:
        self.drop()
        return True


c = Cache()
print(c.compute())
try:
    print(c.twice())
except TypeError:
    print("twice")
try:
    print(c.look())
except TypeError as error:
    print("look", error)
try:
    print(c.loop())
except TypeError:
    print("loop")
print(c.shown())
c.total = 4
try:
    print(c.either())
except TypeError:
    print("either")
head = Node(1)
head.next = Node(2)
if head.next is not None:
    print(head.next.value)
try:
    c.compute()
    c.drop()
    print("left")
finally:
    print("done")
c.total = 4
try:
    if c.total is not None and c.dropped():
        print(c.total + 1)
except TypeError:
    print("after the test")
