import json
from enum import Enum, IntEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 3


class Perm(int, Enum):
    READ = 4
    WRITE = 2


def show(n: int) -> None:
    print(
        n,
        repr(n),
        f"{n}",
        f"{n:>5}",
        str(n),
        type(n).__name__,
        isinstance(n, Level),
        isinstance(n, int),
    )
    print(
        n + 1,
        n * 2,
        -n,
        ~n,
        n | 8,
        n == 1,
        n < 3,
        bool(n),
        hash(n) == hash(int(n)),
        json.dumps(n),
        json.dumps({n: n}),
    )
    print(
        [n],
        (n, 1),
        {n: n},
        {n},
        [10, 20, 30, 40, 50, 60, 70, 80][n],
        int(n),
        abs(n),
        round(n),
    )


show(Level.LOW)
show(Level.HIGH)
show(Perm.READ)
show(7)
names: dict[int, str] = {1: "one"}
names[Level.LOW] = "low"
names[Level.HIGH] = "high"
print(names)
items: list[int] = [Level.LOW, 2, Perm.WRITE]
print(items, sorted(items), max(items), sum(items))


def named(n: int) -> str:
    if isinstance(n, Level):
        return n.name.lower()
    return "no level"


def maybe(n: int | None) -> str:
    return "level" if isinstance(n, Level) else "other"


print(named(Level.HIGH), named(3), maybe(Level.LOW), maybe(None), maybe(1))


def of_either(x: Level | int) -> str:
    if isinstance(x, Level):
        return "member " + x.name
    return "number " + repr(x)


def of_text(x: int | str) -> str:
    if isinstance(x, Level):
        return "member " + x.name
    return repr(x)


def matched(n: int) -> str:
    match n:
        case Level():
            return "a level"
        case Level.LOW:
            return "low"
        case 5:
            return "five"
        case _:
            return "none"


kept: int = Level.HIGH
print(of_either(kept), of_either(Level.LOW), of_either(3))
print(of_text(kept), of_text(Level.LOW), of_text(3), of_text("a"))
print(
    matched(kept),
    matched(1),
    matched(5),
    matched(6),
    isinstance(kept, (str, Level)),
    isinstance(kept, Perm),
)


def same(n: int) -> bool:
    return n is Level.LOW


def differs(n: int) -> bool:
    return Level.LOW is not n


def one(a: int, b: int) -> tuple[bool, bool]:
    return a is b, a is not b


low: int = Level.LOW
print(same(low), same(Level.HIGH), same(1), differs(low), differs(1))
print(one(low, Level.LOW), one(low, 1), one(low, Level.HIGH), one(7, 7), one(7, 8))
