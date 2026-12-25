"""An attribute is what any method stores: its type is that of all the stores."""


class Split:
    def __init__(self, text: str) -> None:
        if text:
            self.parts = text.split(",")
            self.size = len(self.parts)
        else:
            self.size = 0

    def upper(self) -> list[str]:
        self.loud = [part.upper() for part in self.parts]
        return self.loud


s = Split("a,b")
print(s.parts, s.size, s.upper(), s.loud)
t = Split("")
print(t.size)
try:
    print(t.parts)
except AttributeError as error:
    print(error)
try:
    print(t.loud)
except AttributeError as error:
    print(error)


class Base:
    def open(self) -> None:
        self.state = "open"


class Door(Base):
    def close(self) -> None:
        self.state = "closed"
        self.locked = True


class Counter:
    def start(self) -> None:
        self.n = 0

    def step(self) -> int:
        self.n += 1
        return self.n


d = Door()
try:
    print(d.state)
except AttributeError as error:
    print(error)
d.open()
print(d.state)
d.close()
print(d.state, d.locked)
b: Base = Door()
b.open()
print(b.state)
c = Counter()
try:
    c.step()
except AttributeError as error:
    print(error)
c.start()
print(c.step(), c.step())


class Reader:
    def load(self, text: str, number: bool) -> None:
        if number:
            self.value = int(text)
        else:
            self.value = text
        self.pair = (1, text)

    def clear(self) -> None:
        self.pair = None


r = Reader()
r.load("5", True)
print(r.value, r.pair)
r.load("5", False)
print(r.value, r.pair)
r.clear()
print(r.pair)


# A subclass always stores what its base may leave out.
class Door2(Base):
    def __init__(self) -> None:
        self.state = "new"


plain = Base()
made = Door2()
doors: list[Base] = [plain, made]
for door in doors:
    try:
        print(door.state)
    except AttributeError as error:
        print(error)
made.open()
print(made.state)


class Shape:
    def text(self) -> str:
        return "shape"


class Circle(Shape):
    def text(self) -> str:
        return "circle"


class Page:
    def __init__(self) -> None:
        self.drawn = Shape()

    def draw(self) -> None:
        self.drawn = Circle()


page = Page()
print(page.drawn.text())
page.draw()
print(page.drawn.text())


# A subclass that stores one of the types of its base's attribute has that one.
class Marked:
    def open(self) -> None:
        self.mark = "open"

    def close(self) -> None:
        self.mark = None


class Sealed(Marked):
    def seal(self) -> None:
        self.mark = "sealed"


def mark_of(marked: Marked) -> str:
    return "no mark" if marked.mark is None else marked.mark


sealed = Sealed()
try:
    print(mark_of(sealed))
except AttributeError as error:
    print(error)
sealed.seal()
print(mark_of(sealed), sealed.mark)
sealed.close()
print(mark_of(sealed), sealed.mark)
sealed.open()
print(mark_of(sealed))
