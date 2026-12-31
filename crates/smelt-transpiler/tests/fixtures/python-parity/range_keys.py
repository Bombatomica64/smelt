"""Equal ranges are one key: in a dictionary, in a set and inside a tuple."""

from dataclasses import dataclass


@dataclass(frozen=True)
class Slot:
    name: str
    hours: range


def dictionary_keys() -> None:
    names: dict[range, str] = {
        range(0): "none",
        range(0, 3, 2): "two",
        range(5): "five",
    }
    print(names[range(2, 1)], names[range(0, 4, 2)], names[range(0, 5, 1)])
    names[range(7, 7, 3)] = "still none"
    names[range(0, 3, 5)] = "one"
    print(len(names), names[range(0, 1)], names.get(range(1, 6), "absent"))
    print(names)
    print(names.pop(range(9, 0)), range(0) in names, range(0, 4, 2) in names)


def set_members() -> None:
    seen: set[range] = {range(0), range(2, 1), range(0, 3, 2), range(0, 4, 2), range(4)}
    print(len(seen), range(3, 3) in seen, range(0, 4, 3) in seen, range(3) in seen)
    seen.add(range(0, 4, 1))
    seen.discard(range(5, 5))
    print(len(seen), seen == {range(4), range(0, 4, 2)}, seen & {range(0, 3, 2)})
    print(frozenset({range(1)}) == frozenset({range(0, 1, 9)}))


def tuple_keys() -> None:
    booked: dict[tuple[str, range], int] = {("mon", range(9, 12)): 1}
    booked["mon", range(9, 12, 1)] = 2
    booked["tue", range(0, 3, 2)] = 3
    booked["tue", range(0, 4, 2)] += 1
    print(booked, ("mon", range(9, 13)) in booked, ("tue", range(0, 3, 2)) in booked)
    pairs = {(range(0), 1), (range(3, 2), 1), (range(0), 2)}
    print(len(pairs), (range(8, 8), 2) in pairs, (range(1), 2) in pairs)


def fields() -> None:
    slots = {Slot("a", range(0, 3, 2)): 1}
    slots[Slot("a", range(0, 4, 2))] = 2
    print(slots, Slot("b", range(0, 3, 2)) in slots)


def hashes() -> None:
    print(
        hash(range(0)) == hash(range(2, 1)),
        hash(range(0, 3, 2)) == hash(range(0, 4, 2)),
    )
    print(
        hash(range(4, 5)) == hash(range(4, 9, 7)),
        hash(range(4, 5)) == hash(range(5, 6)),
    )
    print(hash(range(0)), hash(range(4, 5)), hash(range(0, 3, 2)), hash((1, range(3))))
    print(range(10**20, 10**20 + 1) == range(10**20, 10**20 + 5, 9))
    print(hash(range(10**20, 10**20 + 1)) == hash(range(10**20, 10**20 + 5, 9)))


dictionary_keys()
set_members()
tuple_keys()
fields()
hashes()
