# A range as a part of a key goes by its numbers, as it does alone.

Span = range | int


def has(rows: set[tuple[int, range]], key: tuple[int, range]) -> bool:
    return key in rows


rows: set[tuple[int, range]] = {(1, range(3))}
print(has(rows, (1, range(0, 3))), has(rows, (1, range(4))), has(rows, (2, range(3))))

# Two ranges with other bounds that are the same numbers.
print(range(0, 3, 2) == range(0, 4, 2), range(0, 3, 2) == range(0, 5, 2))
print(hash(range(0, 3, 2)) == hash(range(0, 4, 2)))
rows.add((5, range(0, 3, 2)))
rows.add((5, range(0, 4, 2)))
print(len(rows), has(rows, (5, range(0, 4, 2))), has(rows, (5, range(0, 5, 2))))

# One number: the step does not count. None: neither does the start.
rows.add((6, range(7, 8, 3)))
print(has(rows, (6, range(7, 9, 5))), has(rows, (6, range(8, 9))))
rows.add((7, range(0)))
print(has(rows, (7, range(5, 2))), has(rows, (7, range(9, 9, 4))), has(rows, (7, range(2, 5, -1))))
print(range(0) == range(5, 2), hash(range(0)) == hash(range(9, 9, 4)))
print(hash((7, range(0))) == hash((7, range(5, 2))))

# Backwards, and past the machine's integers.
big = 2**70
rows.add((8, range(5, 0, -2)))
rows.add((9, range(big, big + 5, 3)))
print(has(rows, (8, range(5, -1, -2))), has(rows, (8, range(1, 6, 2))))
print(has(rows, (9, range(big, big + 6, 3))), has(rows, (9, range(big, big + 7, 3))))

# In a dictionary, nested, and in a tuple of any length.
names: dict[tuple[range, tuple[str, range]], str] = {(range(2), ("a", range(0, 9, 4))): "first"}
names[(range(0, 2), ("a", range(0, 12, 4)))] = "second"
print(len(names), names[(range(0, 2, 1), ("a", range(0, 10, 4)))])
many: dict[tuple[range, ...], int] = {(range(1), range(0)): 1}
print(many.get((range(0, 1, 5), range(3, 3))), many.get((range(1),)))

# In a union, beside a number and beside a tuple.
spans: set[Span] = {range(0, 3, 2), 4}
print(range(0, 4, 2) in spans, range(0, 5, 2) in spans, 4 in spans, 0 in spans)
spans.add(range(0, 4, 2))
print(len(spans))
mixed: dict[range | tuple[int, range], str] = {range(5, 5): "none", (1, range(3)): "pair"}
print(mixed[range(0)], mixed[(1, range(0, 3))], len(mixed))


def code(value: Span) -> int:
    return hash(value)


print(code(range(0, 3, 2)) == code(range(0, 4, 2)), code(range(0)) == code(range(2, 1)))

frozen = frozenset({range(3), range(0, 3)})
print(len(frozen), frozen == frozenset({range(0, 3, 1)}))
