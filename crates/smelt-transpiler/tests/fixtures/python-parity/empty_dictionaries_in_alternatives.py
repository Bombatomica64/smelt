from typing import Any


def size(rows: dict[str, int] | str) -> int:
    return len(rows)


def pick(flag: bool, rows: dict[str, int]) -> dict[str, int]:
    return {} if flag else rows


def either(flag: bool, rows: dict[str, int]) -> str:
    got = {} or rows
    other = rows or {}
    shown = "no" if flag else {}
    return f"{got} {other} {shown} {len(shown)}"


print(pick(True, {"a": 1}), pick(False, {"a": 1}), either(True, {"a": 1}), either(False, {}))
print({} or "no", {} and "no", {None: None} or "no", size({"a": 1}), size("abc"))
value: Any = {} or 0
print(value, {None: None} and [1])
