from collections import Counter, defaultdict
from dataclasses import dataclass, field
from typing import Any


@dataclass
class Page:
    items: list[int] = field(default_factory=list)
    count: int = 0

    def first(self, default: int = 0) -> int:
        return self.items[0] if self.items else default


def counted(a: Any) -> None:
    a.update("abca")
    a.update({"a": 2, "z": 1})
    a.update(z=5)
    print(a, a["q"], len(a), a.copy() == a)


def paged(a: Any, page: Any) -> None:
    for name, value in a.items():
        print(name, value)
    print(a.count(1) if isinstance(a, list) else a.keys())
    calls = [page.first(default) for default in (1, 2)]
    print(calls, page.first())

    def later() -> int:
        return page.first(default=9)

    print(later())


counted(Counter("aab"))
paged({"n": 1}, Page())
paged(defaultdict(int, {"n": 1}), Page([4]))
