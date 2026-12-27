from typing import Any


class Tag:
    def __init__(self, text: str) -> None:
        self.text = text

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Tag) and self.text == other.text


class Sub(Tag):
    pass


class Alone:
    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Alone):
            return NotImplemented
        return self.n == other.n


def is_tag(x: object, tag: Tag) -> bool:
    return x == tag


def is_alone(x: Any, one: Alone) -> bool:
    return one == x and not one != x


print(is_tag(Tag("a"), Tag("a")), is_tag(Sub("a"), Tag("a")), is_tag(Tag("b"), Sub("a")), is_tag("a", Tag("a")), is_tag(None, Tag("a")))
print(is_alone(Alone(1), Alone(1)), is_alone(Alone(2), Alone(1)), is_alone(1, Alone(1)))
things: list[object] = [1, "a", Alone(3), Tag("z")]
print(Alone(3) in things, things.index(Sub("z")), things.count(Tag("q")), [Alone(3)] == [things[2]])
maybe: Tag | int | None = Tag("m")
print(maybe == Tag("m"), maybe == things[3])
