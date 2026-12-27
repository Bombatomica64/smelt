from __future__ import annotations

import a

LIMIT = 10


def twice(value: a.A) -> int:
    return value.n * 2


def largest[T](items: list[T], owner: a.A) -> T:
    return items[owner.n]
