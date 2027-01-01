from collections import OrderedDict, deque
from collections.abc import KeysView, Set


def pick(kind: int) -> set[int] | frozenset[int]:
    return {1, 2} if kind else frozenset({2, 3})


def shown(kind: int) -> KeysView[int] | set[int]:
    return {1: "a", 2: "b"}.keys() if kind else {2, 5}


def merged(kind: int) -> dict[str, int] | OrderedDict[str, int]:
    return {"a": 1} if kind else OrderedDict([("b", 2)])


class Tags:
    def __init__(self, tags: Set[int]) -> None:
        self.tags = tags

    def joined(self, more: Set[int]) -> Set[int]:
        return more | self.tags


def sets() -> None:
    for kind in (0, 1):
        for other in (0, 1):
            a = pick(kind)
            b = pick(other)
            print(
                sorted(a | b), a & b, sorted(a - b), sorted(a ^ b), type(a | b).__name__
            )
        print(
            sorted(pick(kind) | {7}),
            type({7} | pick(kind)).__name__,
            type(frozenset({7}) | pick(kind)).__name__,
            pick(kind) - {2},
        )
        print(
            sorted(shown(kind) | {9}),
            sorted({9} | shown(kind)),
            sorted(shown(kind) & pick(1)),
        )
        print(merged(kind) | {"z": 3})
    print(
        sorted(Tags({1}).joined({2})),
        sorted(Tags(frozenset({1})).joined({2})),
        type(Tags({1}).joined(frozenset({2}))).__name__,
    )


class Holder:
    def __init__(self, kind: int) -> None:
        self.items: list[int] | tuple[int, ...] = [1] if kind else (1,)
        self.tags: set[int] | frozenset[int] = {1} if kind else frozenset({1})
        self.line: list[int] | deque[int] = [1] if kind else deque([1])


def updates() -> None:
    for kind in (0, 1):
        held = Holder(kind)
        items, tags, line = held.items, held.tags, held.line
        held.tags |= {2}
        held.line += [2]
        print(held.tags, tags, held.line, line, items)
        other = held.tags
        other -= {1}
        print(other, held.tags)
        kept = held.line
        kept += (4, 5)
        print(kept, held.line)


sets()
updates()


def grown(
    xs: list[int] | tuple[int, ...], table: dict[str, list[int] | tuple[int, ...]]
) -> None:
    before = xs
    xs += (9,)
    print(xs, before, xs is before)
    table["a"] += (3,)
    xs = [0]
    xs += [1]
    print(xs, table)


grown([1], {"a": [1]})
grown((1,), {"a": (1,)})
several: list[int] | tuple[int, ...] = (1, 2)


def widen() -> None:
    global several
    several += (3,)


widen()
print(several)
