"""A `TypedDict` made of others, and one of its dictionaries where the first is asked."""

from typing import NotRequired, Required, TypedDict


class Base(TypedDict):
    id: int
    note: NotRequired[str]


class Child(Base):
    name: str
    extra: NotRequired[int]


class Third(Child, total=False):
    flag: bool
    must: Required[int]


def bump(b: Base) -> Base:
    b["id"] += 1
    b["note"] = "bumped"
    return b


c: Child = {"id": 1, "name": "c"}
print(bump(c) is c, c)
c["extra"] = 4
print(c, len(c), c["note"])
t: Third = {"must": 1, "id": 2, "name": "t"}
print(bump(t), t)
b: Base = {"id": 2}
print(b == c, bump(b), b)
bases: list[Base] = [b, c, t]
for base in bases:
    print(base["id"], base.get("note"), base)
