"""Writes to a value of one of several `TypedDict`s."""

from typing import NotRequired, TypedDict


class A(TypedDict):
    n: int
    note: NotRequired[str]


class B(TypedDict):
    n: int
    note: str
    extra: NotRequired[int | None]


def change(v: A | B, k: str) -> None:
    v["n"] = v["n"] * 2
    v["n"] += 1
    v["note"] = "x"
    v["note"] += "y"
    v["n"], v["note"] = 7, v["note"] + "z"
    print(v, v.get("note", "none"), k in v, len(v))
    print(list(v.items()), dict(v))
    print(v == {"n": 7, "note": "xyz"}, v != v.copy())


a: A = {"n": 1}
b: B = {"note": "b", "n": 2, "extra": None}
change(a, "n")
change(b, "zz")
rows: list[A | B] = [a, b]
for row in rows:
    for key in row:
        print(key, end=" ")
    print([k for k in row], row["n"])
