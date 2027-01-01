from typing import Any


def first(rows: list[dict[str, Any]]) -> Any:
    best = None
    for row in rows:
        if best is None or row["n"] > best:
            best = row["n"]
    return best


def mixed(rows: list[dict[str, Any]]) -> str:
    found = None
    if not rows:
        found = 3
    for row in rows:
        found = row["id"]
    return f"{found} {found is None}"


def several(rows: list[Any]) -> str:
    size, end, (low, high) = 0, None, (None, 1)
    for row in rows:
        size += 1
        end = row
        low = row
        high += 1
    return f"{size} {end} {low} {high}"


def texts(lines: list[str]) -> str:
    size, end = 0, None
    for line in lines:
        size += 1
        end = line
    if end is not None:
        end = end.upper()
    return f"{size} {end}"


def pair(lines: list[str]) -> str:
    one = two = None
    for line in lines:
        one, two = line, len(line)
    return f"{one} {two}"


def taken(rows: list[Any]) -> str:
    left = None
    right = None
    for row in rows:
        left, right = row
    return f"{left} {right}"


def looped(rows: list[Any]) -> str:
    row = None
    for row in rows:
        pass
    return str(row)


def given() -> tuple[int, None]:
    return 1, None


def answered(line: str) -> str:
    size, end = given()
    if line:
        end = line
    return f"{size} {end}"


def typed(line: str) -> str:
    end = None
    if line:
        end = 2
    if len(line) > 1:
        end = line
    return f"{end}"


def sliced(rec: dict[str, Any]) -> str:
    inside = None
    for code, value in rec["f"]:
        if code == "1":
            inside = value[:3]
    return str(inside)


data: list[dict[str, Any]] = [{"id": "a", "n": 1}, {"id": "b", "n": 3}]
print(first(data), first([]), mixed(data), mixed([]))
print(several([1, "x"]), several([]), texts(["a", "b"]), texts([]))
print(pair(["ab"]), pair([]), taken([(1, "b")]), taken([]))
print(looped([1, "b"]), looped([]), answered("l"), answered(""))
print(typed(""), typed("a"), typed("ab"), sliced({"f": [("1", "2001")]}), sliced({"f": []}))
