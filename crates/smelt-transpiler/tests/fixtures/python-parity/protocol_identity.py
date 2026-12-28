from dataclasses import dataclass
from typing import Protocol


class Named(Protocol):
    @property
    def name(self) -> str: ...


class Shape(Protocol):
    def area(self) -> int: ...


@dataclass(frozen=True)
class Tag:
    name: str

    def area(self) -> int:
        return 1


def as_named(who: Named) -> Named:
    return who


def as_shape(who: Shape) -> Shape:
    return who


tag = Tag("a")
twin = Tag("a")
print(
    as_named(tag) is as_named(tag),
    as_named(tag) is as_named(twin),
    as_named(tag) == as_named(twin),
)
print(
    as_shape(tag) is as_shape(tag),
    as_shape(tag) is as_shape(twin),
    as_shape(tag) == as_shape(twin),
)
print(as_shape(tag) is tag, as_named(tag) is not twin)
