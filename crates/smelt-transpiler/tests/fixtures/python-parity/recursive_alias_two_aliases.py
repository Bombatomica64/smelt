import json

type A = int | list[A]
type B = int | str | list[B]
type J = None | bool | int | float | str | list[J] | dict[str, J]


def total(v: B) -> int:
    if isinstance(v, int):
        return v
    if isinstance(v, str):
        return len(v)
    return sum(total(x) for x in v)


def depth(v: A) -> int:
    if isinstance(v, list):
        return 1 + max([depth(x) for x in v], default=0)
    return 0


a: A = [1, [2, [3]]]
b: B = [1, [2, [3]]]
c: B = [1, ["2", [3]]]
print(a == b, b == a, a == c, a != c)
print(total(b), total(c), depth(a))
j: J = {"a": [1, 2.5, None, True], "b": {"c": "x"}}
k: J = json.loads('{"a": [1, 2.5, null, true], "b": {"c": "x"}}')
print(j == k, a == j, j == a)
pairs: list[tuple[A, B]] = [(a, c), (1, "1"), (1, 1)]
print([x == y for x, y in pairs], pairs)
seen: dict[str, A] = {"a": a}
print(a in [a], seen, [1, [2, [3]]] == a)
print(json.dumps(j), str(j), repr(k), f"{a} {c}")


def wrap[T](v: T) -> list[T]:
    return [v]


print(wrap(a), wrap(b), wrap(j))
