from dataclasses import dataclass
from typing import Any


@dataclass(frozen=True)
class Tag:
    name: str


tag: Any = Tag("a")
twin: Any = Tag("a")
print(tag is twin, tag == twin)
held: list[Any] = [tag, twin, 1, "x", None]
print([item is tag for item in held], [item is twin for item in held])


def same(one: object, other: object) -> bool:
    return one is other


print(same(Tag("b"), Tag("b")), same(tag, tag), same(held[0], tag))
