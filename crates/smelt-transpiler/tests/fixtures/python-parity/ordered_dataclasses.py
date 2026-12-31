from dataclasses import dataclass, field
from typing import ClassVar, Generic, TypeVar

T = TypeVar("T", int, str)


@dataclass(order=True)
class Version:
    major: int
    minor: int = 0
    label: str = field(default="", compare=False)
    seen: ClassVar[int] = 3


@dataclass(order=True)
class Patch(Version):
    fix: int = 0


@dataclass(order=True)
class Job:
    priority: float
    name: str = field(compare=False)
    tags: list[str] = field(default_factory=list)
    parent: "Version | None" = None


@dataclass(frozen=True, order=True)
class Empty:
    pass


@dataclass(order=True)
class Box(Generic[T]):
    item: T


@dataclass(order=True)
class Pair[A]:
    left: int
    right: A = field(compare=False)


def main() -> None:
    old, new = Version(1, 2, "b"), Version(1, 3, "a")
    print(old < new, old <= new, old > new, old >= new, old <= Version(1, 2, "z"))
    print(sorted([new, old, Version(0)]), min(new, old), max([old, new]))
    patches = [Patch(1, 2, "", 3), Patch(1, 2, "", 1), Patch(0, 9)]
    patches.sort(reverse=True)
    print(patches)
    mixed: list[Version] = [old, patches[0]]
    try:
        print(sorted(mixed))
    except TypeError as error:
        print("TypeError", error)
    try:
        print(mixed[0] < mixed[1])
    except TypeError as error:
        print("TypeError", error)
    jobs = [Job(2.0, "z"), Job(1.0, "y", ["b"]), Job(1.0, "x", ["a"])]
    print([job.name for job in sorted(jobs)])
    print(Empty() < Empty(), Empty() <= Empty())
    print(Box(2) > Box(1), Box("a") >= Box("b"), Pair(2, "a") < Pair(3, "b"))
    ranked = sorted([(new, "n"), (old, "o")])
    print(
        [name for _, name in ranked], max(old, new, key=lambda version: -version.minor)
    )
    try:
        print(sorted([Job(1.0, "a", [], old), Job(1.0, "b", [], None)]))
    except TypeError as error:
        print("TypeError", error)
    heap = {1: new, 2: old}
    print(sorted(heap.items(), key=lambda entry: entry[1])[0])
    print(max("a", "bbb", "cc", key=len), min(3, -4, key=abs))


main()
