# A named tuple is the tuple of its fields: either finds the other in a container.
from typing import NamedTuple


class Reading(NamedTuple):
    value: float
    label: str


class Other(NamedTuple):
    value: float
    label: str


readings: list[Reading] = [Reading(1.5, "a"), Reading(2.5, "b")]
print((1.5, "a") in readings, (1.5, "b") in readings)
print((2.5, "b") not in readings, (9.5, "b") not in readings)
pairs: list[tuple[float, str]] = [(1.5, "a")]
print(Reading(1.5, "a") in pairs, Reading(1.5, "b") in pairs, pairs.count(Reading(1.5, "a")))
print(Other(1.5, "a") in readings, Other(1.5, "z") in readings)
print((1.5, "a") in {Reading(1.5, "a")}, (1.5, "a") in {Reading(1.5, "a"): 1})
print((1.5, "a") in (Reading(1.5, "a"), Reading(2.5, "b")))
print((1.5, "a") == readings[0], readings[0] == (1.5, "b"))


# One with an `__eq__` and a `__hash__` of its own is looked up by them.
class Key(NamedTuple):
    part: int

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Key) and self.part % 2 == other.part % 2

    def __hash__(self) -> int:
        return hash(self.part % 2)


keys: set[Key] = {Key(1)}
print(Key(3) in keys, Key(2) in keys, (1,) in keys, (1, 2) in keys)
points: set[tuple[float, str]] = {(1.5, "a")}
print(Reading(1.5, "a") in points, Reading(1.5, "b") in points, (1, 2, 3) in {Reading(1.5, "a")})
