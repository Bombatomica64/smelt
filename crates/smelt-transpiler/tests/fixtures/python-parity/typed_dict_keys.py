"""Reads, writes and removals of the keys of a `TypedDict`, in the order they were written."""

from typing import NotRequired, TypedDict


class Point(TypedDict):
    x: int
    y: int
    label: NotRequired[str]
    note: NotRequired[str | None]


class Options(TypedDict, total=False):
    width: int
    names: list[str]


p: Point = {"y": 2, "x": 1}
print(p, len(p), list(p))
p["note"] = None
p["label"] = "a"
print(p, "note" in p, "label" in p, "label" not in p)
p["x"] += 5
p["label"] += "b"
print(p["x"], p["label"], p["note"])
del p["note"]
print(p, "note" in p)
p["note"] = "it's"
print(p, p.get("note"), p.get("label", "none"), p.get("x", 0))
print(p.pop("label"), p.pop("label", "gone"), p)
print(p.setdefault("label", "new"), p.setdefault("label", "newer"), p)
o: Options = {}
print(o, bool(o), len(o), o == {})
o.setdefault("names", []).append("n")
o["width"] = 3
print(o, bool(o))
for key in o:
    print(key)
q: Point = {"x": 1, "y": 2}
r: Point = {"y": 2, "x": 1}
print(q == r, q is r, q != p, [q] == [r], q in [p, r])
if "label" in p:
    print(p["label"].upper())
label = q.get("label")
if label is not None:
    print(label)
else:
    print("no label")
try:
    print(q["label"])
except KeyError as error:
    print("KeyError", error)
