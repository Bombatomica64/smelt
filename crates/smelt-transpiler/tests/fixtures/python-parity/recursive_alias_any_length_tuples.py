type Nested = int | tuple[Nested, ...]


def flat(n: Nested) -> list[int]:
    if isinstance(n, int):
        return [n]
    return [x for part in n for x in flat(part)]


print(flat((1, (2, (3, 4)), 5)))
n: Nested = (1, (2,))
print(n, n == (1, (2,)))
es: dict[Nested, str] = {n: "x", 1: "y"}
print(es[n], es[(1, (2,))], es)
t: tuple[tuple[int, ...], ...] = ((1, 2), (3,))
print(t, [sum(x) for x in t])
deep: Nested = (1, (2, (3, (4, (5,)))))
print(deep, flat(deep), hash(deep) == hash((1, (2, (3, (4, (5,)))))))
