"""A list goes on through more names, records, calls and closures."""

from collections.abc import Callable
from dataclasses import dataclass, field
from enum import StrEnum


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


def count(items: list[str]) -> int:
    return len([item for item in items if isinstance(item, Color)])


@dataclass
class Box:
    items: list[str] = field(default_factory=list)


def same(items: list[str]) -> list[str]:
    return items


def pick(first: list[str], second: list[str], left: bool) -> list[str]:
    return first if left else second


def through_local() -> None:
    kept: list[str] = [Color.RED]
    second = kept
    third = second
    third.append(Color.BLUE)
    print(kept, count(kept))


def through_box() -> None:
    kept: list[str] = [Color.RED]
    box = Box(kept)
    box.items.append(Color.BLUE)
    inner = box.items
    inner.append("x")
    print(kept, count(box.items))


def through_calls() -> None:
    kept: list[str] = [Color.RED]
    same(kept).append(Color.BLUE)
    chosen = pick(kept, [], True)
    chosen.append("y")
    print(kept, count(kept))


def through_tables() -> None:
    kept: list[str] = [Color.RED]
    table = {"a": kept}
    table["a"].append(Color.BLUE)
    groups = [kept, ["z"]]
    groups[0].append("w")
    for group in groups:
        group.append("v")
    print(kept, count(kept), [count(group) for group in groups])


def through_closure() -> None:
    kept: list[str] = [Color.RED]

    def put(item: str) -> None:
        kept.append(item)

    put(Color.BLUE)
    adder: Callable[[str], None] = kept.append
    adder("u")
    print(kept, count(kept))


def through_option(kept: list[str] | None) -> None:
    if kept is not None:
        kept.append(Color.BLUE)


def through_tuple() -> None:
    kept: list[str] = [Color.RED]
    pair = (kept, 1)
    pair[0].append(Color.BLUE)
    first, _ = pair
    first.append("t")
    through_option(kept)
    print(kept, count(kept))


through_local()
through_box()
through_calls()
through_tables()
through_closure()
through_tuple()
