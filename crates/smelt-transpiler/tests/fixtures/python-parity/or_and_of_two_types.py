"""`or` and `and` of operands of two types: the result is either of them."""


class Box:
    def __init__(self, n: int) -> None:
        self.n = n

    def __bool__(self) -> bool:
        return self.n > 0

    def __repr__(self) -> str:
        return f"Box({self.n})"


def name(value: str | None) -> str | int:
    return value or 7


def found(value: Box | None, other: list[int]) -> Box | list[int]:
    return value or other


def both(value: str | None, size: int) -> str | int | None:
    return value and size


def shown(value: str | int) -> str:
    return f"text {value.upper()}" if isinstance(value, str) else f"number {value + 1}"


def called(n: int) -> int:
    print("called", n)
    return n


def main() -> None:
    y = 1.5 if len("ab") == 3 else 0
    print(y or 3.5, y and 3.5, y or "none", (y or 2) + 1)
    print(name("a"), name(""), name(None), shown(name(None)), shown(name("k")))
    print(found(Box(1), [1]), found(Box(0), [1]), found(None, [2]))
    print(both("a", 3), both("", 3), both(None, 3))
    print(
        "" or 0 or [] or "last",
        "a" and 1 and [2],
        0 or called(3),
        "x" or called(4),
        "" and called(5),
        "y" and called(6),
    )
    text = "" or 5
    print(shown(text), len("abc") or "empty", {} or "no", {"a": 1} or "no")
    flag = True and "yes"
    print(flag, False or 3, True or 3, (None or 4) == 4)


main()
