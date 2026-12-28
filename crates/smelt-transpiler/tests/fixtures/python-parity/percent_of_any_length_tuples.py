"""`%` takes the items of a tuple of any length, counted when it runs."""

from typing import Any


def rows(count: int) -> tuple[int, ...]:
    return tuple(range(count))


def words(*args: str) -> str:
    return "%s and %s" % args


def loose(*args: object) -> str:
    return "%s/%d" % args


def main() -> None:
    row: tuple[Any, ...] = (1, "b")
    print("%s-%s" % row)
    print("%d, %d, %d" % rows(3))
    print("%s" % rows(1), "[%s]" % ("only",))
    print(words("salt", "pepper"), loose("a", 2))
    try:
        print("%s %s" % rows(3))
    except TypeError as error:
        print(error)
    try:
        print("%s" % rows(0))
    except TypeError as error:
        print(error)


main()
