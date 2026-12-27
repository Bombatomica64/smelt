from typing import Any


def attempt(seen: set[Any], item: Any) -> str:
    try:
        seen.add(item)
    except TypeError:
        return "TypeError"
    return "ok"


def key(table: dict[Any, int], item: Any) -> str:
    try:
        table[item] = 1
        return f"{table[item]}"
    except TypeError:
        return "TypeError"


def inside(table: dict[Any, int], item: Any) -> str:
    try:
        return f"{item in table}"
    except TypeError:
        return "TypeError"


print([attempt(set(), x) for x in (1, "a", (1, 2), None, 2.5)])
for bad in ([1], {1: 2}, {1}, (1, [2])):
    print(attempt(set(), bad), key({}, bad), inside({1: 1}, bad))
