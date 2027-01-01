from typing import Any


def texts(lines: list[str]) -> str:
    line = None
    for line in lines:
        pass
    return f"{line}"


def pairs(rows: list[tuple[str, int]]) -> str:
    name = None
    size = None
    for name, size in rows:
        pass
    return f"{name} {size}"


def numbered(lines: list[str]) -> str:
    at = None
    for at, line in enumerate(lines):
        if line == "b":
            break
    return f"{at} {at is None}"


def keyed(rows: dict[str, int]) -> str:
    last = None
    for last, size in rows.items():
        if size > 1:
            break
    return "none" if last is None else last.upper()


def walrus(rows: list[Any]) -> str:
    found = None
    if rows and (found := rows[0]):
        return f"got {found}"
    return f"no {found}"


def nested(rows: list[Any]) -> str:
    low = None
    high = None
    for _, (low, high) in rows:
        pass
    return f"{low} {high}"


def numbers(rows: list[int]) -> int:
    size = 0
    for size in rows:
        pass
    return size


kept = None
for kept in ["p", "q"]:
    pass
print(kept)
print(texts(["a", "b"]), texts([]), pairs([("a", 1)]), pairs([]))
print(numbered(["a", "b", "c"]), numbered([]), keyed({"a": 1, "b": 2}), keyed({}))
print(walrus([7]), walrus([0]), walrus([]), nested([(1, (2, "x"))]), nested([]), numbers([4, 5]))


def used(rows: list[str]) -> str:
    row = None
    for row in rows:
        row = row.upper() + row
        print(row, len(row))
    return f"{row}"


def other(rows: list[float]) -> float:
    size = 1.0
    last, size = 0.5, 2.0
    for last, size in zip(rows, rows):
        pass
    return last + size


def caught(names: list[str]) -> str:
    name = "none"
    for name in names:
        show = lambda: name
        print(show())
    else:
        print("end", name)
    return name


print(used([]), used(["a"]), other([]), other([3.5]), caught([]), caught(["x", "y"]), numbers([]))
