class Child:
    def __init__(self) -> None:
        self.name = "c"


class Box:
    x: int | None
    items: list[int] | None
    child: Child | None

    def __init__(self) -> None:
        self.x = None
        self.items = None
        self.child = None

    def reset(self) -> None:
        self.x = None
        self.items = None
        self.child = None


b = Box()
if b.x is None:
    b.x = 4
print(b.x + 1)
b.reset()
try:
    print(b.x + 1)
except TypeError:
    print("none again")
if b.items is None:
    b.items = [1]
b.items.append(2)
b.items[0] = 9
b.items.extend([5])
print(b.items)
kept = b.items
b.items.append(7)
print(kept)
b.reset()
try:
    b.items.append(3)
except (TypeError, AttributeError) as e:
    print(type(e).__name__, e)
try:
    print(len(b.items))
except TypeError as e:
    print("len", e)
if b.child is None:
    b.child = Child()
b.child.name = "d"
print(b.child.name)
b.reset()
try:
    print(b.child.name)
except AttributeError as e:
    print("attr", e)

total: int | None = None


def clear() -> None:
    global total
    total = None


def run() -> None:
    global total
    if total is None:
        total = 3
    print(total * 2)
    clear()
    try:
        print(total * 2)
    except TypeError as e:
        print("global", type(e).__name__)


run()
