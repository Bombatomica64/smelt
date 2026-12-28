import json


class Box:
    def __init__(self, n: int) -> None:
        self.n = n


def show(x: int) -> None:
    print(x, str(x), repr(x), f"{x}", f"{x:>6}|", "%s" % x, "%d" % x)


def kinds(x: int) -> None:
    print(
        type(x).__name__,
        isinstance(x, bool),
        isinstance(x, int),
        x is True,
        not x,
        bool(x),
    )


def maths(x: int, y: int) -> None:
    print(
        x + y,
        x - y,
        x * y,
        -x,
        +x,
        abs(x),
        x + 1,
        x // 1,
        x % 2,
        x**2,
        x / 1,
        x << 1,
        x >> 0,
    )
    print(x & y, x | y, x ^ y, x & 3, x | 2, 1 ^ x, int(x), float(x), round(x))


def compare(x: int) -> None:
    print(
        x == 1,
        x == True,
        x == 1.0,
        x < 2,
        x >= 1,
        x in [1],
        x in {1},
        min(x, 5),
        max(x, 0),
    )


def given() -> int:
    return True


def main() -> None:
    show(True)
    show(1)
    kinds(True)
    kinds(1)
    maths(True, False)
    maths(True, True)
    maths(1, 0)
    compare(True)
    y: int = True
    print(y, given(), Box(False).n)
    box = Box(2)
    box.n = True
    print(box.n, box.n + 1)
    xs: list[int] = [True, 2]
    xs.append(False)
    xs[1] = True
    xs.insert(0, 7)
    print(
        xs,
        sum(xs),
        max(xs),
        min(xs),
        sorted(xs),
        sorted(xs, reverse=True),
        xs.count(1),
        xs.index(1),
        xs[y],
    )
    d: dict[int, str] = {1: "a"}
    print(d[y], d[True], y in d)
    d[y] = "b"
    d[0] = "zero"
    print(d)
    e: dict[int, str] = {y: "first"}
    e[1] = "second"
    print(e, json.dumps(e))
    s: set[int] = {1}
    s.add(y)
    print(s, len(s))
    t: set[int] = {y, 1, 5}
    print(sorted(t), len(t))
    print(json.dumps(xs), json.dumps({"k": y}))
    values: dict[str, int] = {"a": True}
    values["b"] = False
    print(values)
    pair: tuple[int, int] = (True, 3)
    print(pair)
    maybe: int | None = True
    print(maybe)
    for i in range(y, 3):
        print(i, end=" ")
    for i in range(y, 9, xs[0]):
        print(i, end=" ")
    for i in reversed(range(y, 3)):
        print(i, end=" ")
    print([i for i in range(3, y, -y)])


main()
