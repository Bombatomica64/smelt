"""A value that is one of several containers works as the container it is."""

from collections import deque
from collections.abc import Iterable, KeysView

Items = (
    list[int]
    | tuple[int, ...]
    | set[int]
    | frozenset[int]
    | range
    | KeysView[int]
    | deque[int]
    | dict[int, str]
)


def looped(xs: Items) -> int:
    n = 0
    for x in xs:
        n += x
    return n


def total(xs: Iterable[int]) -> int:
    return sum(xs)


def show(xs: Items) -> None:
    print(xs, f"{xs}", len(xs), bool(xs), isinstance(xs, list))
    print(looped(xs), total(xs), sum(xs), max(xs), min(xs), sorted(xs))
    print(list(xs), tuple(xs), set(xs), [*xs, 0], list(map(str, xs)), list(zip(xs, xs)))
    print(
        [x + 1 for x in xs],
        any(x > 3 for x in xs),
        [i for i, _ in enumerate(xs)],
        next(iter(xs)),
    )
    print(3 in xs, 9 in xs, 9 not in xs)


def give(which: int) -> tuple[int, ...] | range | set[int]:
    if which == 0:
        return (1, 2)
    return range(3) if which == 1 else {4}


class Holder:
    def __init__(self, items: list[int] | KeysView[int] | deque[int]) -> None:
        self.items = items


def grow(holder: Holder, names: dict[int, int], queue: deque[int]) -> None:
    try:
        for x in holder.items:
            if x > 5:
                break
            names[x + 1] = 1
            queue.append(x + 1)
    except RuntimeError as error:
        print("raised", error)
    print(holder.items)


def main() -> None:
    names = {3: "a", 4: "b"}
    every: list[Items] = [
        [3, 4],
        (3, 4),
        {3, 4},
        frozenset({3, 4}),
        range(3, 5),
        names.keys(),
        deque([3, 4]),
        names,
    ]
    for xs in every:
        show(xs)
    print([sum(give(which)) for which in range(3)], [give(which) for which in range(3)])
    # A list, a view and a deque are the ones they were made from.
    numbers = [1]
    ones = {1: 1}
    queue = deque([1])
    holders = [Holder(numbers), Holder(ones.keys()), Holder(queue)]
    numbers.append(7)
    for holder in holders:
        grow(holder, ones, queue)
    kept: list[int] | KeysView[int] = [0]
    print(kept)
    kept = ones.keys()
    ones[50] = 1
    print(kept, len(kept))


main()
