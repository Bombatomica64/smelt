from enum import IntEnum
from dataclasses import dataclass
class Level(IntEnum):
    LOW = 1
@dataclass
class M:
    a: int
def mixed() -> None:
    t = (2.5, 1, "a", None, True)
    print(2.5 in t, 1 in t, "a" in t, None in t, False in t, 1.0 in t, 2 in t, "b" in t)
    print(Level.LOW in t, Level.LOW in (2.5, None), M(1) in (M(1), 2), 2 in (M(1), 2), M(2) in (M(1), 2))
    u: int | str = "a"
    print(u in t, u in (1, 2.0), [1] in ([1.0], 3), (1, 2) in ((1.0, 2), "x"))
    x = 3
    print(x not in (1, 2.0), x in (3.0, "a"), 0 in (False, "a"))
def with_nan() -> None:
    nan = float("nan")
    t = (nan, 1)
    print(nan in t, t == (nan, 1), 1 in t, t.count(nan), t.index(1), t.count(1.0))
mixed()
with_nan()
