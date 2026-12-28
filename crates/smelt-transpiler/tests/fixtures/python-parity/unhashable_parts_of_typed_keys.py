from collections.abc import Callable
from dataclasses import dataclass


@dataclass(frozen=True)
class Route:
    stops: list[int]


@dataclass(frozen=True)
class Trip:
    route: Route
    name: str


def store(d: dict[Route, int]) -> None:
    d[Route([1])] = 1


def member(s: set[Trip]) -> None:
    s.add(Trip(Route([1]), "a"))


def hashed() -> None:
    print(hash(Route([2])))


def tried(run: Callable[[], None]) -> None:
    try:
        run()
    except TypeError as error:
        print(error)


tried(lambda: store({}))
tried(lambda: member(set()))
tried(hashed)
