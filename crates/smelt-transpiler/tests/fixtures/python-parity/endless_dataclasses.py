"""A dataclass one of whose type parameters grows; the other one stays."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Generic, Optional, TypeVar

T = TypeVar("T")
K = TypeVar("K")


@dataclass
class Level(Generic[K, T]):
    key: K
    value: T
    below: Optional[Level[K, list[T]]] = None
    notes: list[K] = field(default_factory=list)


def depth(level: Level[str, T]) -> int:
    return 1 if level.below is None else 1 + depth(level.below)


level = Level("k", 2, Level("j", [3, 4]))
print(level.key.upper(), level.value + 1, depth(level))
print(level)
print(level == Level("k", 2, Level("j", [3, 4])), level == Level("k", 3))
print(level != Level("k", 2, Level("j", [3, 5])))
level.notes.append("note")
print(level.notes[0].upper(), level.below.value[1] if level.below else None)
