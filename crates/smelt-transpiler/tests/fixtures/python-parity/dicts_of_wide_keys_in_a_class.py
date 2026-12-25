from typing import Any
import json


class Reg:
    def __init__(self) -> None:
        self.by: dict[tuple[int, str | None], list[str]] = {}
        self.any: dict[Any, Any] = {}
        self.mixed: dict[int | str, dict[str | None, int]] = {}

    def put(self, a: int, b: str | None, v: str) -> None:
        if (a, b) not in self.by:
            self.by[(a, b)] = []
        self.by[(a, b)].append(v)
        self.any[(a, b)] = v
        self.any[a] = self.any.get(a, 0) + 1
        inner = self.mixed.setdefault(a, {})
        inner[b] = inner.get(b, 0) + 1


r = Reg()
r.put(1, None, "x")
r.put(1, None, "y")
r.put(2, "k", "z")
print(r.by, r.any, r.mixed, sep="\n")
print(len(r.any), 1 in r.any, "q" in r.any, (1, None) in r.any)
for (a, b), vs in r.by.items():
    print(a, b, vs)
counts: dict[str | None, int] = {}
for w in ["a", None, "a", None, None]:
    counts[w] = counts.get(w, 0) + 1
print(counts, max(counts.values()), sum(counts.values()), {k: v for k, v in counts.items() if v > 2})
print({v: k for k, v in counts.items()}, dict(counts) == counts)
mixed: dict[int | str, int] = {1: 1, "a": 2, True: 3}
print(mixed, mixed[1], mixed["a"], list(mixed.keys()))
mixed.clear()
print(mixed, not mixed)
other: dict[Any, int] = {1: 1, 1.0: 2, True: 3, "1": 4}
print(other, json.dumps({"n": 1}))
