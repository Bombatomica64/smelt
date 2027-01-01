from typing import Any


def repeated[T](x: T, times: int = 2) -> list[T]:
    return [x] * times


def first[T](xs: list[T]) -> T:
    return xs[0]


def push[K, V](d: dict[K, V], k: K, v: V) -> None:
    d[k] = v


loose: Any = repeated
print(loose(3), loose("a", times=3))
head: Any = first
print(head(["x", "y"]), head([1, 2]))
rows: Any = [1, 2]
print(head(rows))
put: Any = push
names: Any = {"a": 1}
put(names, "b", 2)
print(names)
fs: list[Any] = [repeated, first]
print(fs[0]("z"), fs[1]([5]))
print(loose is repeated, fs[0] is repeated)


def call(f: Any) -> Any:
    return f([5])


def given() -> Any:
    return first


class Box:
    def __init__(self, f: Any) -> None:
        self.f = f


held: list[Any] = [first]
held.append(first)
print(held[0]([5]), held[1]([5]))
print(call(first), given()([5]))
d: dict[str, Any] = {"a": first}
d["b"] = first
print(d["a"]([5]), d["b"]([5]))
t: tuple[Any, int] = (first, 1)
print(t[0]([5]))
print(Box(first).f([5]))
b = Box(None)
b.f = first
print(b.f([5]))
print(call(f=first))
print(held[0] is first, d["a"] is t[0])
