from dataclasses import dataclass, field
from collections.abc import Iterator

type Json = None | bool | int | float | str | list[Json] | dict[str, Json]
type Nested = int | list[Nested]


@dataclass
class Entry:
    name: str
    value: Json = None
    log: list[Json] = field(default_factory=list)


def leaves(value: Json) -> Iterator[Json]:
    if isinstance(value, list):
        for item in value:
            yield from leaves(item)
    elif isinstance(value, dict):
        for item in value.values():
            yield from leaves(item)
    else:
        yield value


def merge(a: Json, b: Json) -> Json:
    if isinstance(a, dict) and isinstance(b, dict):
        out: dict[str, Json] = dict(a)
        for key, item in b.items():
            out[key] = merge(out[key], item) if key in out else item
        return out
    return b


def total(n: Nested) -> int:
    return n if isinstance(n, int) else sum(total(x) for x in n)


def find(value: Json, *path: str | int) -> Json:
    for step in path:
        if isinstance(value, list) and isinstance(step, int):
            value = value[step]
        elif isinstance(value, dict) and isinstance(step, str):
            value = value.get(step)
        else:
            return None
    return value


e = Entry("a", {"k": [1, None]})
e.log.append(e.value)
e.log.append("s")
print(e, e == Entry("a", {"k": [1, None]}), Entry("b"))
print(list(leaves({"a": [1, None], "b": {"c": "x", "d": 1.5}})))
print(merge({"x": 1, "y": {"z": 1}}, {"y": {"w": [2]}, "v": None}))
print(total([1, [2, [3, 4]], 5]), total(7))
print(find({"a": [1, {"b": "deep"}]}, "a", 1, "b"), find([1], "x"))
table: dict[str, Json] = {"a": 1}
table.update({"b": [True]})
table.setdefault("c", {})
print(table, sorted(table), table.pop("a"), len(table), [v for v in table.values() if v])
pair: tuple[Json, Json] = ([1], "x")
print(pair, pair[0], {k: v for k, v in zip("ab", pair)})
