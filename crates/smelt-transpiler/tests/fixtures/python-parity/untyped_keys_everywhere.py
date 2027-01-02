import json
from collections import Counter, OrderedDict, defaultdict
from typing import Any

Rows = list[dict[str, Any]]


def literal(key: Any) -> dict[str, int]:
    out: dict[str, int] = {key: 1, "z": 2}
    return out


def comprehension(rows: Rows) -> dict[str, int]:
    out: dict[str, int] = {row["id"]: row["n"] for row in rows}
    return out


def members(rows: Rows) -> set[str]:
    out: set[str] = {row["id"] for row in rows}
    out.add(rows[0]["id"])
    out.update(row["id"] for row in rows)
    out |= {rows[0]["id"]}
    return out


def updated(rows: Rows) -> dict[str, int]:
    out: dict[str, int] = {}
    for row in rows:
        out.update({row["id"]: row["n"]})
    return out


def merged(other: dict[Any, int]) -> dict[str, int]:
    out: dict[str, int] = {"first": 0}
    out.update(other)
    return out


def pairs(rows: Rows) -> dict[str, int]:
    out: dict[str, int] = dict([(row["id"], row["n"]) for row in rows])
    return out


def groups(rows: Rows) -> dict[str, list[int]]:
    out: dict[str, list[int]] = {}
    for row in rows:
        if row["id"] not in out:
            out[row["id"]] = []
        out[row["id"]].append(row["n"])
    return out


def nested(rows: Rows) -> dict[str, dict[str, int]]:
    out: dict[str, dict[str, int]] = {}
    for row in rows:
        out.setdefault(row["id"], {})[row["id"]] = row["n"]
    return out


def unpacked(rows: Rows) -> dict[str, int]:
    out: dict[str, int] = {}
    for row in rows:
        out[row["id"]], other = row["n"], 1
    return out


def defaults(rows: Rows) -> dict[str, list[int]]:
    out: dict[str, list[int]] = defaultdict(list)
    counts: defaultdict[str, int] = defaultdict(int)
    ordered: OrderedDict[str, int] = OrderedDict()
    for row in rows:
        out[row["id"]].append(row["n"])
        counts[row["id"]] += row["n"]
        ordered[row["id"]] = row["n"]
    print(dict(counts), list(ordered.items()))
    return dict(out)


def counted(rows: Rows) -> list[tuple[str, int]]:
    counts: Counter[str] = Counter(row["id"] for row in rows)
    counts.update([rows[0]["id"]])
    counts[rows[0]["id"]] += 1
    return counts.most_common()


def by_loop(rows: Rows) -> dict[str, int]:
    out: dict[str, int] = {}
    for key, value in [(row["id"], row["n"]) for row in rows]:
        out[key] = value
    return out


def pair_key(rows: Rows) -> dict[tuple[str, int], int]:
    out: dict[tuple[str, int], int] = {}
    for row in rows:
        out[(row["id"], row["n"])] = 1
        out[row["id"], row["n"]] += 1
    return out


class Table:
    def __init__(self) -> None:
        self.held: dict[str, int] = {}

    def put(self, key: Any) -> None:
        self.held[key] = self.held.get(key, 0) + 1
        self.held[key] += 1


def asked(key: Any) -> bool:
    try:
        literal(key)
    except TypeError:
        return False
    return True


rows: Rows = [{"id": "a", "n": 1}, {"id": "b", "n": 2}, {"id": "a", "n": 3}]
print(literal("a"), comprehension(rows), sorted(members(rows)), updated(rows))
print(merged({"k": 1}), pairs(rows), groups(rows), nested(rows), unpacked(rows))
print(defaults(rows), counted(rows), by_loop(rows), pair_key(rows))
table = Table()
table.put("x")
table.put("x")
print(table.held)
print(json.dumps(groups(rows)))
