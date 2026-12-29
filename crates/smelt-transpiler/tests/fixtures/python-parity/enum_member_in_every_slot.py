# Slots of every kind, and the ways values go between them.
from collections.abc import Callable, Iterator
from dataclasses import dataclass, field
from enum import IntEnum, StrEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 2


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


def is_level(value: int) -> bool:
    return isinstance(value, Level)


def passed(value: int) -> bool:
    return is_level(value)


def kinds(values: list[int]) -> list[str]:
    return [type(v).__name__ for v in values]


def same(value: int) -> int:
    return value


@dataclass
class Job:
    name: str
    level: int = Level.LOW
    marks: list[str] = field(default_factory=list)

    def raised(self) -> int:
        self.level = Level.HIGH
        return self.level

    @property
    def urgent(self) -> bool:
        return self.level is Level.HIGH


class Store:
    limit: int = 3

    def __init__(self, first: int, *, second: int = Level.HIGH) -> None:
        self.first = first
        self.second: int = second
        self.seen: dict[str, int] = {}

    def put(self, key: str, value: int) -> None:
        self.seen[key] = value

    def levels(self) -> list[str]:
        return [key for key, value in self.seen.items() if isinstance(value, Level)]


def each(limit: int) -> Iterator[int]:
    yield Level.LOW
    yield limit


def chosen(flag: bool) -> int:
    return Level.HIGH if flag else 5


def apply(f: Callable[[int], int], value: int) -> int:
    return f(value)


def described(color: str) -> str:
    match color:
        case Color():
            return "color"
        case _:
            return "text"


def last(values: list[int]) -> int:
    found = 0
    for value in values:
        found = value
    return found


print(is_level(Level.LOW), is_level(1), passed(Level.LOW), passed(1))
print(kinds([Level.LOW, 2]), kinds([1]), same(Level.LOW), same(4) + 1)
job = Job("a")
print(job, job.urgent)
print(job.raised())
print(job.urgent, job, Job("b", 7), Job("c", level=Level.HIGH).level + 1)
store = Store(Level.LOW)
store.put("x", Level.LOW)
store.put("y", 4)
print(
    store.levels(),
    store.seen,
    store.first,
    store.second + 1,
    sum(store.seen.values()),
    store.limit,
)
print(
    [is_level(v) for v in each(3)],
    is_level(chosen(True)),
    is_level(chosen(False)),
    apply(same, Level.HIGH),
)
print(
    described(Color.RED),
    described("red"),
    repr(last([1, Level.HIGH])),
    last([Level.LOW]) + 1,
)
pairs: list[tuple[str, int]] = [("a", Level.LOW), ("b", 2)]
print(pairs, [(name, n * 2) for name, n in pairs], pairs[0][1] is Level.LOW)
levels: list[int] = [Level.HIGH, 1]
levels.append(Level.LOW)
levels.sort()
print(
    levels, levels.index(2), max(levels), min(levels), levels.pop() + 1, repr(levels[0])
)
held: int = Level.LOW
print(repr(held), held)
held = 9
print(repr(held), held)
maybe: int | None = Level.HIGH
print(repr(maybe), maybe is None, maybe + 1 if maybe is not None else 0)
