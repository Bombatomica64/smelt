class Box:
    def __init__(self) -> None:
        self.n = 1
        self.items = [1, 2, 3]

box = Box()

class Noisy:
    def touch(self) -> None:
        box.n += 1
        box.items[0] = box.n
    def __str__(self) -> str:
        self.touch()
        return "s"
    def __repr__(self) -> str:
        self.touch()
        return "r"
    def __eq__(self, other: object) -> bool:
        self.touch()
        return True
    def __hash__(self) -> int:
        self.touch()
        return 1
    def __lt__(self, other: "Noisy") -> bool:
        self.touch()
        return False
    def __len__(self) -> int:
        self.touch()
        return 2
    def __bool__(self) -> bool:
        self.touch()
        return True

def pair(a: int, b: object) -> None:
    print(a, b)

x = Noisy()
y = Noisy()
pair(box.n, str(x))
pair(box.items[0], str(x))
pair(box.n, f"{x}")
pair(box.items[0], repr(x))
pair(box.n, x == y)
pair(box.items[0], x == y)
pair(box.n, x < y)
pair(box.n, len(x))
pair(box.n, x in [y])
pair(box.items[0], len({x, y}))
pair(box.n, len(sorted([x, y])))
pair(box.items[0], [y].index(x))
pair(box.n, bool(x))
pair(box.n, str([x]))
pair(box.items[0], [y].count(x))
d = {x: 1}
pair(box.n, d[y])
pair(box.items[0], d.get(y))
pair(box.n, not x)
pair(box.n, 1 if x else 2)
# An object of a known class is tested and added by a call of its own method, also where
# a list, a tuple, a union or an optional holds it.
class Count:
    def __init__(self, value: int) -> None:
        self.value = value
    def __bool__(self) -> bool:
        box.n += 1
        return self.value > 0
    def __add__(self, other: "Count") -> "Count":
        box.n += 1
        return Count(self.value + other.value)

counts = [Count(0), Count(1)]
maybe: Count | None = counts[1]
either: Count | int = counts[1]
pair(box.n, any(counts))
pair(box.n, all(counts))
pair(box.n, any(count for count in counts))
pair(box.n, sum(counts, Count(2)).value)
pair(box.n, 1 if maybe else 2)
pair(box.n, bool(either))
pair(box.n, any([maybe]))
pair(box.n, all((counts[1], counts[1])))
pair(box.n, len([count for count in counts if count]))
pair(box.n, len(list(filter(None, counts))))
# How often a set or a dict compares is its own affair, so each line starts anew.
def anew(change: int = 1) -> int:
    box.n = change
    return change


anew()
pair(box.n, len([min([x, y]), max([x, y])]))
anew()
pair(box.n, y in d)
anew()
pair(box.n, len(dict(d)))
pair(box.n, len(d.copy()) + len(list(d)) + len(list(d.items())))
s = {x}
anew()
pair(box.n, len(s.copy()) + len(set(s)) + len(list(s)))
anew()
pair(box.n, len(set([x, y])))
anew()
pair(box.n, len(dict([(x, 1), (y, 2)])))
anew()
pair(box.n, x in (y,))
anew()
pair(box.n, len(set((x, y))))
anew()
pair(box.n, {x} <= {y})
anew()
pair(box.n, {x} == {y})
anew()
pair(box.n, {x}.isdisjoint({y}))
anew()
pair(box.n, len({x} | {y}))
anew()
# Last, since an exception converts its arguments when it is made, and CPython when it
# is printed: only the value read before is the same.
pair(box.n, type(ValueError(x)).__name__)
