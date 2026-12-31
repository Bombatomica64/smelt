from dataclasses import dataclass
from enum import IntEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 2


@dataclass(order=True)
class Version:
    major: int
    minor: int


def main() -> None:
    levels: list[tuple[Level, str]] = [(Level.HIGH, "a"), (Level.LOW, "b")]
    levels.sort()
    print([(int(level), name) for level, name in levels])
    versions: list[tuple[Version, int]] = [
        (Version(2, 0), 1),
        (Version(1, 5), 3),
        (Version(1, 5), 2),
    ]
    versions.sort()
    print(versions)
    versions.sort(reverse=True)
    print(versions[0])
    mixed: list[tuple[int | float, str]] = [(2, "a"), (1.5, "b"), (2, "A")]
    mixed.sort()
    print(mixed)
    maybe: list[tuple[int, str | None]] = [(2, None), (1, "a"), (3, None)]
    maybe.sort()
    print(maybe)
    maybe.append((2, "x"))
    try:
        maybe.sort()
    except TypeError as error:
        print("TypeError", error)
    print(len(maybe))
    nans: list[tuple[float, int]] = [(2.0, 1), (float("nan"), 2), (1.0, 3)]
    nans.sort()
    print(nans)
    lists: list[list[str]] = [["b"], ["a", "z"], ["a"]]
    lists.sort()
    print(lists)
    shared = lists
    lists.sort(reverse=True)
    print(shared)
    empties: list[tuple[()]] = [(), ()]
    empties.sort()
    print(empties)
    nothing: list[None] = [None]
    print(sorted(nothing, key=lambda each: (1, each)))
    try:
        print(sorted([(1, None), (1, None)], key=lambda row: row))
    except TypeError as error:
        print("TypeError", error)
    try:
        print(min((1, None), (1, "a"), key=lambda row: row))
    except TypeError as error:
        print("TypeError", error)


main()
