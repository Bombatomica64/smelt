def fill(table: dict[int | str, int]) -> None:
    table["filled"] = 1


def fill2(table: dict[int | None, int]) -> None:
    table[None] = 1


class Box:
    def __init__(self, table: dict[int | None, int]) -> None:
        self.table = table


a: dict[int | str, int] = {}
b = a
b[1] = 1
fill(a)
print(a, b, a is b, a == b)
c: dict[int | None, int] = {}
d = c
d[1] = 1
fill2(c)
print(c, d, c is d, c == d)
box = Box(c)
box.table[8] = 8
del c[None]
print(box.table, c, c.pop(1), c.popitem(), c)
e: dict[tuple[int, str | None], list[int]] = {}
f = e
f[(1, None)] = [2]
e[(1, None)].append(3)
print(e, f, len(e), list(e), [k for k, v in e.items()])
for key, value in e.items():
    print(key, value)
