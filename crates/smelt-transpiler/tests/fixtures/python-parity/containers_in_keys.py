from collections.abc import Callable
from dataclasses import dataclass


class Spot:
    def __init__(self, at: int) -> None:
        self.at = at

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Spot) and self.at == other.at

    def __hash__(self) -> int:
        return hash(self.at)


Key = int | list[int] | dict[str, int] | dict[int, int] | set[int]


def tried(name: str, run: Callable[[], int]) -> None:
    try:
        print(name, run())
    except TypeError as error:
        print(name, error)


def added(key: Key) -> int:
    seen: set[Key] = {1}
    seen.add(key)
    return len(seen)


def stored(key: Key) -> int:
    held: dict[Key, int] = {1: 1}
    held[key] = 2
    return held[1]


def paired(items: list[int]) -> int:
    held: dict[tuple[int, list[int]], int] = {}
    held[(1, items)] = 2
    return len(held)


# A union that is no key, whose parts say nothing of a hash.
def longest(left: list[int] | Exception, right: list[int] | Exception) -> bool:
    return left == right


def routes() -> None:
    held: dict[tuple[Spot, ...], str] = {(Spot(1), Spot(2)): "there"}
    print(held[(Spot(1), Spot(2))], (Spot(2),) in held)


tried("number", lambda: added(2))
tried("same number", lambda: added(1))
tried("list", lambda: added([1]))
tried("dict", lambda: added({"a": 1}))
tried("numbered dict", lambda: added({1: 1}))
tried("set", lambda: added({1}))
tried("stored number", lambda: stored(1))
tried("stored list", lambda: stored([1]))
tried("tuple", lambda: paired([1]))
print(longest([1], [1]), longest([1], ValueError("a")))
routes()


@dataclass(frozen=True)
class Route:
    stops: list[int]


def caught(key: Key, route: Route) -> None:
    try:
        held: dict[Key, int] = {}
        held[key] = 1
        print("stored", len(held))
    except TypeError as error:
        print("caught", error)
    try:
        print("found", key in {1, 2})
        seen: set[Key] = {1}
        print("among", key in seen)
    except TypeError as error:
        print("caught", error)
    try:
        print("set", len({key}))
    except TypeError as error:
        print("caught", error)
    try:
        print("dict", len({key: 1}))
    except TypeError as error:
        print("caught", error)
    try:
        print("set of a list", len(set([key])))
    except TypeError as error:
        print("caught", error)
    try:
        print("dict of a list", len(dict([(key, 1)])))
    except TypeError as error:
        print("caught", error)
    try:
        ways: dict[Route, int] = {}
        ways[route] = 1
    except TypeError as error:
        print("caught", error)


caught(1, Route([1]))
caught([1], Route([]))
