"""`self.last = None` in one method, a number in another."""

from dataclasses import dataclass


class Cache:
    def __init__(self) -> None:
        self.last = None
        self.total = 0

    def put(self, n: int) -> None:
        self.last = n
        self.total += n


c = Cache()
print(c.last)
c.put(4)
print(c.last, c.total)


class Tally:
    def __init__(self, start: float) -> None:
        self.start = start
        self.total = 0
        self.label = None

    def add(self, x: float) -> None:
        self.total = self.total + x

    def reset(self) -> None:
        self.start = 0
        self.label = "reset"
        self.low, self.high = 1, "z"


tally = Tally(1.5)
print(tally.total, tally.label)
tally.add(0.5)
print(tally.total)
tally.reset()
print(tally.label, tally.low, tally.high)
if tally.label is not None:
    print(tally.label.upper())


class Shape:
    def name(self) -> str:
        return "shape"


class Square(Shape):
    def name(self) -> str:
        return "square"


@dataclass
class Holder:
    size: int

    def fill(self) -> None:
        self.shape = Shape()
        self.sizes = {"a": self.size}

    def swap(self) -> None:
        self.shape = Square()


h = Holder(2)
print(h)
h.fill()
print(h.shape.name(), h.sizes, h)
h.swap()
print(h.shape.name(), h == Holder(2))


class Broken(Exception):
    def note(self, text: str) -> None:
        self.text = text


broken = Broken("x")
broken.note("why")
print(broken.text, broken)
