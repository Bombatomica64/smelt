from collections import Counter, defaultdict
from typing import Any


def attempt(label: str, work: Any) -> None:
    try:
        print(label, work())
    except (TypeError, KeyError) as error:
        print(label, type(error).__name__)


def store(key: Any) -> dict[str, int]:
    out: dict[str, int] = {}
    out[key] = 1
    return out


def store_int(key: Any) -> dict[int, int]:
    out: dict[int, int] = {1: 5}
    out[key] = 1
    return out


def store_float(key: Any) -> dict[float, int]:
    out: dict[float, int] = {1.0: 5}
    out[key] = 1
    return out


def store_bool(key: Any) -> dict[bool, int]:
    out: dict[bool, int] = {}
    out[key] = 1
    return out


def store_tuple(key: Any) -> dict[tuple[str, int], int]:
    out: dict[tuple[str, int], int] = {}
    out[key] = 1
    return out


def store_optional(key: Any) -> dict[str | None, int]:
    out: dict[str | None, int] = {}
    out[key] = 1
    return out


def add_up(rows: list[dict[str, Any]]) -> dict[str, int]:
    out: dict[str, int] = {}
    for row in rows:
        out[row["id"]] = out.get(row["id"], 0) + 1
        out[row["id"]] += 10
    return out


def set_default(key: Any) -> dict[str, list[int]]:
    out: dict[str, list[int]] = {}
    out.setdefault(key, []).append(1)
    out.setdefault(key, []).append(2)
    return out


def by_default(key: Any) -> dict[str, int]:
    out: defaultdict[str, int] = defaultdict(int)
    out[key] += 1
    out[key] += 1
    return dict(out)


def counted(key: Any) -> dict[str, int]:
    out: Counter[str] = Counter()
    out[key] += 1
    out[key] += 1
    return dict(out)


def ask(key: Any) -> str:
    table: dict[str, int] = {"a": 1, "1": 2, "None": 3, "True": 4}
    return f"{key in table} {table.get(key)} {table.get(key, 9)} {table.pop(key, 8)} {len(table)}"


def ask_int(key: Any) -> str:
    table: dict[int, int] = {1: 1}
    return f"{key in table} {table.get(key)} {table.get(key, 9)} {table.pop(key, 8)} {len(table)}"


def read(key: Any) -> int:
    table: dict[str, int] = {"a": 1, "1": 2, "None": 3}
    return table[key]


def remove(key: Any) -> dict[str, int]:
    table: dict[str, int] = {"a": 1, "1": 2, "None": 3}
    del table[key]
    return table


def popped(key: Any) -> int:
    table: dict[str, int] = {"a": 1, "1": 2, "None": 3}
    return table.pop(key)


def members(key: Any) -> str:
    items: set[str] = {"a", "1", "None"}
    there = key in items
    items.discard(key)
    return f"{there} {len(items)}"


def member_remove(key: Any) -> int:
    items: set[str] = {"a", "1", "None"}
    items.remove(key)
    return len(items)


def member_add(key: Any) -> list[str]:
    items: set[str] = {"a"}
    items.add(key)
    return sorted(items)


print(store("a"))
print(store_int(2), store_int(1))
print(store_float(2.5), store_float(1.0))
print(store_bool(True))
print(store_tuple(("a", 1)))
print(store_optional("a"), store_optional(None))
print(add_up([{"id": "a"}, {"id": "b"}, {"id": "a"}]))
print(set_default("k"), by_default("k"), counted("k"))
values: list[Any] = ["a", "zz", 1, True, 1.0, None, ("a", 1), ["a"], {"a": 1}]
for value in values:
    attempt("ask", lambda: ask(value))
    attempt("ask_int", lambda: ask_int(value))
    attempt("read", lambda: read(value))
    attempt("remove", lambda: remove(value))
    attempt("popped", lambda: popped(value))
    attempt("members", lambda: members(value))
    attempt("member_remove", lambda: member_remove(value))
print(member_add("b"))
