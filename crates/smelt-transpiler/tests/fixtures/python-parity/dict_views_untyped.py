from typing import Any

d = {"a": 1}
ks = d.keys()
d["b"] = 2
print("b" in ks, len(ks), ks)


def show(value: Any) -> None:
    print(type(value).__name__, value, len(value), value == value)


def same(one: Any, other: Any) -> bool:
    return one is other


def first[T](value: T) -> T:
    return value


show(ks)
show(d.items())
show(d.values())
kept: Any = ks
d["c"] = 3
print(kept, "c" in kept, kept == {"a", "b", "c"}, kept | {"z"} == {"a", "b", "c", "z"})
print(same(ks, ks), same(ks, d.keys()), first(ks), first(d.values()), first(ks) is ks)
print([x for x in kept], list(kept), sorted(kept))
maybe = d.keys() if len(d) > 2 else None
print(maybe, maybe is None)
if maybe:
    print(len(maybe))
