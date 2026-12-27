from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence
from dataclasses import dataclass, field
from enum import Enum, IntEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 3


class Perm(int, Enum):
    READ = 4


@dataclass
class Job:
    level: int
    marks: list[int] = field(default_factory=list)
    best: int | None = None


def shown(xs: Sequence[int]) -> str:
    return f"{xs!r} {xs[0]!r} {xs[0]} {max(xs)!r} {sorted(xs)!r} {sum(xs)!r}"


def pairs(m: Mapping[str, int]) -> list[int]:
    return [v for v in m.values()]


def walked(xs: Iterable[int]) -> list[int]:
    return list(xs)


def steps() -> Iterator[int]:
    yield Level.LOW
    yield 2
    yield from [Level.HIGH, Perm.READ]


def called(f: Callable[[], int]) -> int:
    return f()


def fed(f: Callable[[Level], str]) -> str:
    return f(Level.HIGH)


def named(n: int) -> str:
    return repr(n)


def level() -> Level:
    return Level.HIGH


def pick(flag: bool) -> int:
    return Level.LOW if flag else 9


def default(n: int = Level.HIGH) -> int:
    return n


def same[T](x: T) -> T:
    return x


def many(*ns: int, **named_ns: int) -> str:
    return f"{ns} {named_ns}"


levels = [Level.HIGH, Level.LOW]
print(shown(levels), shown((Level.LOW, Perm.READ)), shown([1, 2]))
print(pairs({"a": Level.LOW, "b": 2}), pairs({"c": Level.HIGH}))
print(
    walked(levels), walked({Level.LOW}), walked(iter(levels)), walked(x for x in levels)
)
print(list(steps()), called(level), called(lambda: Level.LOW), fed(named))
print(
    pick(True), repr(pick(True)), repr(pick(False)), repr(default()), repr(default(2))
)
job = Job(Level.LOW, [Level.HIGH], Perm.READ)
job.marks.append(Level.LOW)
job.marks[0] = Perm.READ
print(job, job == Job(1, [4, 1], 4), repr(job.level), repr(job.best))
n: int = Level.LOW
print(repr(same(n)), repr(same(Level.LOW)), many(n, 2, a=n, b=Level.HIGH))
n += 1
print(repr(n), repr(Level.LOW + 1))
d: dict[int, str] = {1: "one"}
d[Level.LOW] = "low"
d[Level.HIGH] = "high"
print(d, d[3], d.get(Level.LOW), list(d), 3 in d)
s: set[int] = {1}
s.add(Level.LOW)
s.add(Level.HIGH)
print(s, Level.LOW in s, 3 in s)
nested: dict[str, list[int]] = {"a": [Level.LOW]}
nested["a"].extend([Level.HIGH, 5])
print(nested, nested["a"].index(3), nested["a"].count(Level.LOW))
t: tuple[int, ...] = (Level.LOW, 2)
print(t, t + (Level.HIGH,), hash(t) == hash((1, 2)))
handlers: dict[str, Callable[[], int]] = {"x": level}
print(
    repr(handlers["x"]()),
    min(Level.HIGH, 5),
    repr(min(Level.HIGH, 5)),
    repr(n or Level.LOW),
)
print(
    f"{t[0]:>4}|{t[0]!s:>10}|{t[0]!r:>18}|{Perm.READ:>10}",
    "%d %s %r" % (t[0], t[0], t[0]),
)


def shifted(n: int) -> int:
    return n + 1


both: tuple[Callable[[], int], Callable[[Level], int]] = (level, shifted)
print(repr(both[0]()), repr(both[1](Level.LOW)))
deep: list[dict[str, tuple[int, list[int]]]] = [{"k": (Level.LOW, [Level.HIGH, 2])}]
print(deep, deep[0]["k"][1][0] is Level.HIGH, deep[0]["k"][0] is Level.LOW)
