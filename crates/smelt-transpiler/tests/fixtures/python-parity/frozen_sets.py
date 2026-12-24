# `frozenset[T]`: an immutable set that is a value, so it is a set member and a
# dict key whatever the order of its members.


def edge(a: int, b: int) -> frozenset[int]:
    return frozenset([a, b])


def equality() -> None:
    left: frozenset[int] = frozenset([1, 2, 3])
    right: frozenset[int] = frozenset([3, 1, 2, 3])
    plain: set[int] = {2, 3, 1}
    print(left == right, len(right))
    print(left == plain, plain == left, left != {1, 2})
    print(left < {1, 2, 3, 4}, left <= right, left < right, left >= {1}, left > {1, 9})


def edges_once() -> None:
    # An undirected graph: each edge is one member, whichever end comes first.
    pairs = [(1, 2), (2, 1), (2, 3), (3, 2), (1, 3)]
    seen: set[frozenset[int]] = set()
    for a, b in pairs:
        seen.add(edge(a, b))
    print(len(seen), edge(3, 1) in seen, edge(1, 4) in seen)
    print({1, 2} in seen)
    weights: dict[frozenset[int], float] = {edge(1, 2): 0.5}
    weights[edge(2, 1)] = 1.5
    weights[edge(2, 3)] = 2.5
    print(len(weights), weights[edge(2, 1)], weights.get(edge(9, 9)))


def nested() -> None:
    groups: frozenset[frozenset[str]] = frozenset(
        [frozenset(["a", "b"]), frozenset(["b", "a"]), frozenset(["c"])]
    )
    print(len(groups), frozenset(["b", "a"]) in groups, frozenset(["a"]) in groups)
    print(sorted(tuple(sorted(group)) for group in groups))
    states: dict[tuple[frozenset[int], str], int] = {}
    states[(frozenset([1, 2]), "x")] = 1
    states[(frozenset([2, 1]), "x")] = 2
    print(len(states), states[(frozenset([1, 2]), "x")])


def algebra() -> None:
    left = frozenset([1, 2, 3])
    right = frozenset([2, 3, 4])
    print(sorted(left | right), sorted(left & right), sorted(left - right), sorted(left ^ right))
    print(sorted(left.union([7, 8])), sorted(left.intersection({3, 9})))
    print(left.isdisjoint({5}), left.issubset({1, 2, 3, 4}), left.issuperset([1]))
    frozen_first = left | {9}
    set_first = {9} | left
    set_first.add(10)
    print(type(frozen_first).__name__, sorted(frozen_first), sorted(set_first))


def text() -> None:
    empty: frozenset[int] = frozenset()
    print(empty, frozenset([1]), [frozenset(["a"])], bool(empty), bool(frozenset([0])))
    print(sum(frozenset([1, 2, 3])), max(frozenset([1.5, 2.5])))
    total = 0
    for number in frozenset([4, 5, 4]):
        total += number
    print(total)


def floats() -> None:
    numbers: frozenset[float] = frozenset([0.0, -0.0, 1.5])
    print(len(numbers), 1.5 in numbers, 2.0 in numbers)
    points: set[frozenset[tuple[float, str]]] = {frozenset([(1.0, "a"), (2.0, "b")])}
    print(frozenset([(2.0, "b"), (1.0, "a")]) in points)


equality()
edges_once()
nested()
algebra()
text()
floats()
