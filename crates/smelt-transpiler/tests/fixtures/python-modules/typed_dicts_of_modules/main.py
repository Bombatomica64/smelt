"""Dictionaries of classes that other modules declare."""

import rows
from extra import Row2, Wide, levels, widen
from rows import Row, Tag, touch

row: Row = {"id": 1}
print(touch(row) is row, row, rows.fresh("n"))
row["tag"] = Tag(name="t", level="high")
wide = widen(row, 3)
wide["id"] = 10
print(wide, wide.get("size"), row, levels([row, wide, {"id": 2}]))
touch(wide)
other: Row2 = {"id": "x"}
print(wide["id"], other, wide["tag"] is row["tag"])
del wide["size"]
print(wide, wide == {"id": 11, "tag": {"name": "t", "level": "high"}})
several: list[rows.Row | Wide] = [wide, rows.fresh("z")]
print(several)
