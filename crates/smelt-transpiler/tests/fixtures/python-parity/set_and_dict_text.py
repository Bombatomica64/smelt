"""The text of a set or a dict whose items are floats, tuples or `None`."""

from typing import TypeVar

T = TypeVar("T")


class Point:
    def __init__(self, x: int) -> None:
        self.x = x

    def __repr__(self) -> str:
        return f"Point({self.x})"


def show(value: T) -> None:
    print(value, [value], str(value), repr(value))


def main() -> None:
    print({1.5}, {(1, 2)}, {None}, {2.0: "x"}, {(1, "a"): 2.5})
    print(str({1.5}), repr({(1, 2)}), f"{ {(1, 'a'): 2} }")
    print([{0.5}], ({1.0}, "a"), {"k": {1.5}}, {1.5: {2.5: None}})
    empty: set[float] = set()
    print(empty, str(empty))
    empty.add(2.0)
    empty.add(2.0)
    print(empty, len(empty), 2.0 in empty)
    maybe: set[float] | None = empty if len(empty) > 5 else None
    print(maybe)
    print({Point(1)}, {Point(2): 1.0}, str({Point(3)}))
    show({1.5})
    show({(1, "b"): [None]})
    try:
        raise ValueError({1.5})
    except ValueError as error:
        print(error, repr(error))


main()
