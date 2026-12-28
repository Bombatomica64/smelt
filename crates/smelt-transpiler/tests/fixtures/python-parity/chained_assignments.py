class Box:
    def __init__(self) -> None:
        self.a = self.b = 1


def tick() -> int:
    print("tick")
    return 3


def main() -> None:
    a = b = c = tick()
    print(a, b, c)
    xs = ys = [1]
    xs.append(2)
    print(ys, xs is ys)
    d: dict[str, int] = {}
    d["x"] = e = 4
    f, g = h = (1, 2)
    print(d, e, f, g, h)
    box = Box()
    box.a = box.b = 7
    print(box.a, box.b)


p = q = 2
print(p, q)
main()


class Slot:
    def __init__(self) -> None:
        self.n = 0
        self.t = ""


def number() -> int:
    print("number")
    return 4


def text() -> str:
    print("text")
    return "t"


def targets() -> None:
    a = [0, 0]
    b = {"k": 0}
    c = ["", ""]
    s = Slot()
    a[0] = b["k"] = number()
    c[0] = c[1] = text()
    s.n = a[1] = number() + 1
    s.t = c[0] = text() + "!"
    print(a, b, c, s.n, s.t)
    i = 0
    a[i] = i = 1
    print(a, i)
    xs = a[0:1] = [7, 8]
    print(xs, a)
    first = second = []
    first.append(1)
    print(second)
    x = y = None
    print(x, y)


class Kind:
    low = high = 3
    names = other = ("a",)


targets()
print(Kind.low, Kind.high, Kind.names is Kind.other)
table = [0, 1]
table[0] = shared = number()
words = [""]
words[0] = word = text()
print(table, shared, words, word)
