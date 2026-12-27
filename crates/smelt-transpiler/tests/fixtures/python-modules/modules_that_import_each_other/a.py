from __future__ import annotations

import b


class A:
    def __init__(self, n: int) -> None:
        self.n = n


def start(a: A) -> int:
    return b.twice(a) + b.LIMIT
