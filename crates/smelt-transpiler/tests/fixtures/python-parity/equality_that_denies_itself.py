from typing import Any


class Never:
    def __init__(self, tag: int) -> None:
        self.tag = tag

    def __eq__(self, other: object) -> bool:
        return False

    def __hash__(self) -> int:
        return self.tag


x: object = Never(1)
y: object = Never(1)
print(x == x, x in [x], [x].index(x), [x] == [x], {x: 1}[x])
print(x == y, x in [y], [x].count(x), [x] == [y], y in {x: 1}, x in {x})
print((x, 1) == (x, 1), (x, 1) == (y, 1), {x} == {x}, {1: x} == {1: x})
a: Any = Never(2)
print(a == a, a in [a], [a].index(a), [a] == [a], {a: 1}[a], [a, a].count(a))
t = Never(3)
print(t == t, t in [t], [t].index(t), [t] == [t], {t: 1}[t], [t, t].count(t))
row = [x, y]
row.remove(y)
print(len(row), row[0] is x)
nan: object = float("nan")
print(nan == nan, nan in [nan], [nan] == [nan])
