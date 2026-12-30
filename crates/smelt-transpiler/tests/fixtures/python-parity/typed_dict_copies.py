"""Spreads, updates, unions, copies and constructions of a `TypedDict`."""

from typing import NotRequired, TypedDict


class Row(TypedDict):
    id: int
    name: str
    tag: NotRequired[str]


def given(n: int, text: str) -> int:
    print("eval", n)
    return n


a: Row = {"name": "a", "id": given(1, "a")}
b: Row = {**a, "id": 2}
c: Row = {**a, "tag": "t"}
d = a.copy()
d["id"] = 9
print(a, b, c, d)
a.update({"id": 5, "tag": "u"})
print(a)
a.update(id=6)
c.update(b)
print(a, c)
e = a | {"name": "z"}
print(e, e["name"])
b |= {"tag": "q"}
print(b)
for k, v in a.items():
    print(k, v)
print(list(a.keys()), list(a.values()), sorted(a), dict(a))
f = Row(id=1, name="f")
g = Row({"id": 1, "name": "f"})
h = Row(f, name="h")
print(f, g, h, f == g, f == {"id": 1, "name": "f"}, f == {"id": 1})
twice: Row = {"id": 1, "name": "x", "id": 2}
print(twice)
print(f"{a} {a!r} {str(a)}")
