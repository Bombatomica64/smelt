from dataclasses import dataclass


@dataclass
class Point:
    x: int


@dataclass(frozen=True)
class Fixed:
    x: int


class Written:
    def __eq__(self, other: object) -> bool:
        return isinstance(other, Written)


class Plain:
    pass


def add(seen: set[object], item: object) -> str:
    try:
        seen.add(item)
    except TypeError:
        return "unhashable"
    return f"{len(seen)} {item in seen}"


items: set[object] = set()
plain = Plain()
print(add(items, Fixed(1)), add(items, Fixed(1)), add(items, plain), add(items, plain), add(items, Plain()))
print(add(items, Point(1)), add(items, Written()), len(items))
