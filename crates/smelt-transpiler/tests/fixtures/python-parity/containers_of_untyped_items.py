from collections import Counter, deque
from typing import Any, Iterator


def names(rows: list[dict[str, Any]]) -> Iterator[Any]:
    for row in rows:
        yield row["id"]


def count(rows: list[dict[str, Any]]) -> None:
    called: Counter[str] = Counter(names(rows))
    mapped: Counter[str] = Counter(map(lambda row: row["id"], rows))
    queue: deque[str] = deque(row["id"] for row in rows)
    kept: set[str] = set(row["id"] for row in rows)
    listed: list[str] = list(row["id"] for row in rows)
    print(called, mapped, queue, sorted(kept), listed)


count([{"id": "a"}, {"id": "b"}, {"id": "a"}])


def made(text: str, flag: bool) -> None:
    import json

    a: deque[str] = deque(json.loads(text))
    b: deque[int] = deque(list())
    c: Counter[str] = Counter(sorted([text, "b"]))
    d: deque[int] = deque(range(3) if flag else [])
    print(a, b, c, d)


made('["x", "y"]', True)
made('{"k": 1}', False)
