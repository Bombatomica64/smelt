"""A `TypedDict` nested in a class, generic, in the slots of containers, and as keyword arguments."""

from collections.abc import Mapping
from typing import Generic, NotRequired, TypedDict, TypeVar

T = TypeVar("T")


class Opts(TypedDict, total=False):
    width: int
    name: str


class Page(TypedDict, Generic[T]):
    items: list[T]
    total: int


class Box:
    class Conf(TypedDict):
        x: int

    def __init__(self, conf: "Box.Conf") -> None:
        self.conf = conf


def size(width: int = 1, name: str = "d") -> str:
    return f"{name}:{width}"


def total(m: Mapping[str, object]) -> int:
    return len(m)


o: Opts = {"name": "n"}
print(size(**o), total(o))
p: Page[int] = {"items": [1, 2], "total": 2}
print(p["items"][0] + p["total"], p)
b = Box({"x": 1})
b.conf["x"] += 5
print(b.conf, b.conf["x"])
s = p.copy()
d: Page[int] = {"items": [*p["items"]], "total": 2}
p["items"].append(3)
print(s, d, s == p, d == p)
flag = len(o) > 0
q: Opts = {"width": 1} if flag else {}
made: list[Opts] = [{"width": i} for i in range(3)]
table: dict[str, Opts] = {"a": {"width": 1}, "b": {}}
table["b"]["name"] = "late"
table["c"] = {"name": "c", "width": 3}
print(q, made, table)


def head(v: Opts | list[Opts]) -> Opts:
    if isinstance(v, list):
        return v[0]
    return v


print(head(o) is o, head(made))
t: tuple[Opts, int] = ({"width": 4}, 1)
first, n = t
print(first["width"] + n, max(made, key=lambda m: m.get("width", 0)))
print({**o, "width": 2}, [*o], ",".join(o), any(k == "name" for k in o))


class Sized(Page[str]):
    more: bool


z: Sized = {"more": True, "items": ["a"], "total": 1}
print(z, z["items"][0].upper(), z.get("total"))
