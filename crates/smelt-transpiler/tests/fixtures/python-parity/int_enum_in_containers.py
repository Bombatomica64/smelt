"""Members of an `IntEnum` as fields, sort keys, dictionary keys, `Any` and JSON."""

import json
from enum import IntEnum
from typing import Any


class Level(IntEnum):
    LOW = 1
    MID = 3
    HIGH = 5


def number(n: int) -> int:
    return n + 1


class Job:
    def __init__(self, name: str, level: Level) -> None:
        self.name = name
        self.level = level


jobs = [Job("a", Level.HIGH), Job("b", Level.LOW), Job("c", Level.MID)]
print(
    [j.name for j in sorted(jobs, key=lambda j: j.level)],
    [j.name for j in sorted(jobs, key=lambda j: (j.level, j.name), reverse=True)],
)
print(
    max(jobs, key=lambda j: j.level).name,
    [j.level for j in jobs if j.level >= Level.MID],
    sorted(j.level for j in jobs),
)
levels = [j.level for j in jobs]
levels.sort()
print(levels, max(levels), min(levels), sum(levels), {Level.LOW, Level.LOW}, (Level.LOW, 2))


x: Any = Level.HIGH
seen: dict[Any, str] = {Level.LOW: "a", "k": "b"}
print(x + 1, x * 2.0, x > 3, x == 5, 5 == x, [x], seen[1], seen[Level.LOW], number(x), 1 in seen, bool(x))
items: list[Any] = [Level.HIGH, 1, "a"]
print(items, items.index(5), items.count(1))


print(json.dumps({"level": Level.HIGH, "all": [Level.LOW, 2]}))
print(hash(Level.LOW) == hash(1), {Level.LOW: 1} == {1: 1}, (Level.LOW, 2) == (1, 2), [Level.LOW] == [1])


titles: dict[Level, str] = {Level.LOW: "low", Level.HIGH: "high"}
print(json.dumps(titles), json.dumps(Level.HIGH), json.dumps([Level.LOW, Level.HIGH]))
mixed: list[int | str | None] = [1, "a", None]
print(json.dumps(mixed))
