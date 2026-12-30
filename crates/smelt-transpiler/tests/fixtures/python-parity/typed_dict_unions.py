"""A value of one of several `TypedDict`s, told apart by a key that is a literal."""

from typing import Literal, NotRequired, TypedDict

Mode = Literal["on", "off"]


class A(TypedDict):
    kind: Literal["a"]
    size: int
    note: NotRequired[str]


class B(TypedDict):
    kind: Literal["b", "bb"]
    size: int
    w: float
    note: str


class C(TypedDict):
    kind: Literal["c"]
    mode: Mode
    w: float


def show(v: A | B | C) -> str:
    match v["kind"]:
        case "a":
            return f"a {v['size']} {v.get('note')}"
        case "b" | "bb":
            return f"b {v['w']} {v['note']}"
        case "c":
            return f"c {v['mode']}"


def guard(v: A | B | C, n: int) -> str:
    match v["kind"]:
        case "a" if n > 1:
            return f"big a {v['size']}"
        case "c":
            return f"c {v['mode']}"
        case other:
            return f"{other} {v['size']}"


def tail(v: A | B | C) -> float:
    if v["kind"] == "a":
        return float(v["size"])
    elif v["kind"] != "c":
        return v["w"] + v["size"]
    return v["w"]


def wide(v: A | B | C) -> float:
    if v["kind"] == "a":
        return 0.0
    return v["w"]


def common(v: A | B) -> None:
    v["size"] += 1
    print(v["size"], v["kind"], "note" in v, v.get("note"), v.get("note", "?"))
    print(v, len(v), list(v), sorted(v.items(), key=lambda p: p[0])[0])
    w = v.copy()
    w["size"] = 99
    print(v["size"], w["size"], v == w)


a: A = {"size": 1, "kind": "a"}
b: B = {"kind": "bb", "size": 2, "w": 2.5, "note": "n"}
c: C = {"kind": "c", "mode": "on", "w": 1.5}
for x in [a, b, c]:
    print(show(x), guard(x, 1), guard(x, 5), tail(x), wide(x))
common(a)
common(b)
try:
    print(a["note"])
except KeyError as e:
    print("KeyError", e)
