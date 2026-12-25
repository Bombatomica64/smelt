from typing import Any

CACHE: dict[float, int] = {1.0: 1, 2.0: 2, 3.0: 3}
NAMES: dict[str, int] = {"a": 1, "b": 2}
ANY: dict[Any, int] = {"a": 1, 2: 2}


def forget(key: float) -> int:
    del CACHE[key]
    return len(CACHE)


def rebind() -> None:
    global CACHE
    CACHE = {9.0: 9}


print(forget(1.0), CACHE.pop(2.0), CACHE.pop(2.0, -1), CACHE)
del NAMES["a"]
print(NAMES, NAMES.setdefault("z", 5), NAMES)
del ANY["a"]
print(ANY, ANY.setdefault("z", 5), ANY, ANY.popitem())
rebind()
try:
    forget(1.0)
except KeyError as e:
    print("KeyError", e)
print(CACHE)
for k in list(NAMES):
    del NAMES[k]
print(NAMES)
pairs: list[dict[str, float]] = [{"a": 1.0}, {"b": 2.0}]
del pairs[0]["a"]
del pairs[-1]["b"]
print(pairs)
