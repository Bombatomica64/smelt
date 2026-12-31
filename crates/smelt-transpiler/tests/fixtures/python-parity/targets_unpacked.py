from collections import deque


def pair() -> tuple[int, tuple[str, float]]:
    return 1, ("a", 2.5)


def numbers() -> list[int]:
    return [1, 2, 3, 4]


def counted(size: int) -> tuple[int, ...]:
    return tuple(range(size))


def main() -> None:
    a, (b, c) = pair()
    print(a, b, c)
    first, *middle, last = numbers()
    print(first, middle, last)
    *init, end = (1, 2, 3)
    print(init, end)
    x, y = [10, 20]
    x, y = y, x
    print(x, y)
    one, two = "ab"
    print(one, two)
    head, *tail = "xyz"
    print(head, tail)
    left, right = deque([1, 2])
    print(left, right)
    lo, hi = sorted({3, 1})
    print(lo, hi)
    p, q = {"k": 1, "m": 2}
    print(p, q)
    k, v = next(iter({"k": 1}.items()))
    print(k, v)
    rows: list[list[int]] = [[1, 2], [3, 4]]
    for s, t in rows:
        print(s + t)
    print([s * t for s, t in rows])
    table: list[tuple[str, tuple[int, int]]] = [("a", (1, 2)), ("b", (3, 4))]
    for name, (low, high) in table:
        print(name, low, high)
    for index, (name, (low, _)) in enumerate(table):
        print(index, name, low)
    for head_, *others in [(1, 2, 3), (4, 5, 6)]:
        print(head_, others)
    many = counted(3)
    m1, m2, m3 = many
    print(m1 + m2 + m3)
    try:
        g, h = many
        print(g, h)
    except ValueError as error:
        print("ValueError", error)
    items = [0, 0, 0]
    items[0], items[2] = 5, 6
    print(items)
    grid = {"a": 1}
    grid["a"], grid["b"] = 2, 3
    print(grid)
    i, items[i] = 1, 9
    print(i, items)


main()
