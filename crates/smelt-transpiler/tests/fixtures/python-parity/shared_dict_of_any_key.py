from typing import Any


def fill(table: dict[Any, int]) -> None:
    table["filled"] = 1


a: dict[Any, int] = {}
b = a
b[1] = 1
fill(a)
print(a, b, a is b, a == b)


class Box:
    def __init__(self, table: dict[Any, Any]) -> None:
        self.table = table


shared: dict[Any, Any] = {(1, "a"): [1]}
box = Box(shared)
box.table[None] = shared.get("nothing")
print(shared, len(box.table), list(shared), list(shared.values()), list(shared.items()))
for k, v in shared.items():
    print(k, v)
copy = dict(shared)
copy.clear()
copy.update({2.5: 1})
print(copy, shared)
