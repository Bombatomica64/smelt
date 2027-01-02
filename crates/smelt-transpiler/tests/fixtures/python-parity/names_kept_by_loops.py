"""Names that a loop binds and that are read after it, where it may have no item."""


def param(x: int, xs: list[int]) -> int:
    for x in xs:
        pass
    return x


def noted(xs: list[int]) -> int:
    x: int = 5
    for x in xs:
        pass
    return x


def unpacked(xs: list[int]) -> int:
    x, y = 1, 2
    for x in xs:
        y += x
    return x + y


def twice(xs: list[int], ys: list[int]) -> int:
    for x in xs:
        pass
    for x in ys:
        pass
    return x


def pairs(rows: list[tuple[str, int]], more: list[tuple[str, int]]) -> str:
    for name, size in rows:
        pass
    for name, size in more:
        print(name, size)
    return f"{name} {size}"


def late(xs: list[int], ys: list[int]) -> list[int]:
    made = []
    for x in xs:
        made.append(lambda: x)
    for x in ys:
        made.append(lambda: x)
    return [each() for each in made]


def shown(xs: list[int]) -> None:
    print(param(3, xs), noted(xs), unpacked(xs), twice([4], xs), late([1, 2], xs))


shown([])
shown([8, 9])
print(pairs([("a", 1)], []), pairs([("a", 1)], [("b", 2)]))
