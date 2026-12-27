from typing import Any


def drop_any(table: dict[Any, int], key: Any) -> str:
    try:
        del table[key]
    except KeyError as e:
        return f"KeyError {e}"
    return "gone"


def drop_str(table: dict[str, int], key: str) -> str:
    try:
        del table[key]
    except KeyError as e:
        return f"KeyError {e}"
    return "gone"


def drop_float(table: dict[float, int], key: float) -> str:
    try:
        del table[key]
    except KeyError as e:
        return f"KeyError {e}"
    return "gone"


class Holder:
    def __init__(self) -> None:
        self.items: dict[int, str] = {1: "a"}

    def drop(self, key: int) -> None:
        del self.items[key]


print(drop_any({1: 1}, 2), drop_any({1: 1}, 1))
print(drop_str({"a": 1}, "b"), drop_str({"a": 1}, "a"))
print(drop_float({1.0: 1}, 2.0), drop_float({1.0: 1}, 1.0))
h = Holder()
h.drop(1)
try:
    h.drop(1)
except KeyError as e:
    print("missing", e)
