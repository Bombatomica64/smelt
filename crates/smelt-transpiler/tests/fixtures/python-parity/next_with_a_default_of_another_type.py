"""`next` with a default of another type, on generators and on objects."""

from collections.abc import Iterator
from dataclasses import dataclass
from typing import Any


@dataclass
class Row:
    name: str
    size: int


class Countdown:
    def __init__(self, start: int) -> None:
        self.start = start

    def __iter__(self) -> "Countdown":
        return self

    def __next__(self) -> int:
        if self.start == 0:
            raise StopIteration
        self.start -= 1
        return self.start


def find(rows: list[Row], name: str) -> Row | None:
    return next((row for row in rows if row.name == name), None)


def size_of(rows: list[Row], name: str) -> int | None:
    found = next((row for row in rows if row.name == name), None)
    return found.size if found is not None else None


def loud(value: str) -> str:
    print("default", value)
    return value


def letters() -> Iterator[str]:
    print("started")
    yield "a"
    yield "b"


def dynamic(it: Any) -> None:
    print(next(it), next(it, "end"), next(it, "end"), next(it, None))
    try:
        next(it)
    except StopIteration as stop:
        print("stopped", stop.args)


def main() -> None:
    rows = [Row("a", 1), Row("b", 2)]
    print(find(rows, "b"), find(rows, "z"), size_of(rows, "a"), size_of(rows, "z"))
    print(next((row.size for row in rows if row.size > 5), "none"))
    print(next((row.size / 2 for row in rows if row.size > 5), 0))
    print(next(iter([True]), 7), next(iter([1.5]), 7), next(iter(rows), 0))
    source = letters()
    print(next(source, loud("x")), next(source, loud("y")), next(source, loud("z")))
    count = Countdown(2)
    print(next(count), next(count, None), next(count, None), next(count, "over"))
    try:
        next(count)
    except StopIteration:
        print("stopped")
    dynamic(iter([1, 2]))
    dynamic(Countdown(2))
    dynamic(letters())
    pairs = {"k": [1, 2]}
    first = next(iter(pairs.values()), None)
    print(first, next(iter(pairs), None))
    print(
        list(map(str, Countdown(3))),
        list(filter(None, Countdown(3))),
        list(filter(lambda n: n > 1, Countdown(3))),
    )


main()
