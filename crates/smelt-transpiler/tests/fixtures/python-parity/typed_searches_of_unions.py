from collections.abc import Callable


class Tag:
    def __init__(self, name: str) -> None:
        self.name = name


# Not even equal to itself.
class Shy(Tag):
    def __eq__(self, other: object) -> bool:
        return False


class Weighed:
    def __init__(self, weight: float) -> None:
        self.weight = weight

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Weighed) and self.weight == other.weight


def pair(left: int | str, right: float | None) -> int | tuple[int | str, float | None]:
    return (left, right)


def double(value: int) -> int:
    return value * 2


def triple(value: int) -> int:
    return value * 3


class Shelf:
    def __init__(self) -> None:
        self.rows: list[int | list[int]] = [1, [2]]
        self.tags: list[Tag | str] = []


NAN = float("nan")


def main() -> None:
    shelf = Shelf()
    print([2] in shelf.rows, shelf.rows.index([2]), shelf.rows.count([2]), 1.0 in shelf.rows)
    shelf.rows.remove([2])
    print(shelf.rows)
    tag = Tag("a")
    shelf.tags = [tag, "a", Tag("a"), tag]
    print(shelf.tags.count(tag), Tag("a") in shelf.tags, "a" in shelf.tags)
    numbers: list[float | str] = [NAN, "x", 1.0]
    print(NAN in numbers, numbers.index(1), numbers.count(NAN))
    columns: list[list[int | str]] = [[1, "a"], ["b"]]
    print(columns[0].index("a"), 1 in columns[0], columns[1].count("b"))
    shy: Tag = Shy("b")
    shy_rows: list[Tag | int] = [1, tag, shy]
    print(shy in shy_rows, shy_rows.index(shy), Shy("b") in shy_rows, shy_rows.count(shy))
    unknown = Weighed(NAN)
    weighed: list[Weighed | str] = ["a", unknown, Weighed(1.0)]
    print(unknown in weighed, Weighed(NAN) in weighed, Weighed(1.0) in weighed)
    weighed.remove(unknown)
    print(len(weighed), weighed.index(Weighed(1.0)))
    steps: list[Callable[[int], int] | int] = [double, 3]
    print(double in steps, triple in steps, steps.index(double), [step == double for step in steps])
    tables: list[dict[str, int] | set[int] | None] = [{"a": 1}, {1, 2}, None]
    print({"a": 1} in tables, {2, 1} in tables, None in tables, tables.index({1, 2}))
    held: set[int | tuple[int | str, float | None]] = {1, (1, None), ("a", 0.0), (True, None)}
    print(len(held), pair(1, None) in held, pair("a", -0.0) in held, pair("a", None) in held)
    try:
        loose: dict[int | list[int], str] = {1: "one"}
        print(loose[1])
        loose[[1]] = "list"
    except TypeError as error:
        print(error)


main()
