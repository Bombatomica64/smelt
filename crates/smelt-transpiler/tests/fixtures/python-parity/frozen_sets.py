"""`frozenset`: a set that nothing changes, and that has a hash."""

from collections.abc import Iterable
from dataclasses import dataclass
from typing import Any

VOWELS = frozenset("aeiou")
UTILITIES = frozenset({"map", "filter", "zip"})
EMPTY: frozenset[int] = frozenset()


@dataclass(frozen=True)
class Rule:
    name: str
    needs: frozenset[str] = frozenset()


def shown(names: Iterable[str]) -> str:
    return ", ".join(sorted(names))


def small(numbers: list[int]) -> frozenset[int]:
    return frozenset(number for number in numbers if number < 10)


def wider(items: frozenset[int | str]) -> int:
    return len(items)


def maybe(flag: bool) -> frozenset[str] | None:
    return UTILITIES if flag else None


def merged(groups: list[frozenset[str]]) -> frozenset[str]:
    total: frozenset[str] = frozenset()
    for group in groups:
        total |= group
    return total


def kind(value: object) -> str:
    if isinstance(value, frozenset):
        return "frozen"
    if isinstance(value, set):
        return "set"
    return "other"


def reads() -> None:
    print(len(VOWELS), "a" in VOWELS, "b" not in VOWELS)
    print(shown(UTILITIES), shown(name.upper() for name in UTILITIES))
    print(EMPTY, frozenset({7}), repr(frozenset(["x"])), f"{frozenset((1.5,))}")
    print(bool(EMPTY), bool(UTILITIES), [n for n in sorted(small([3, 40, 5]))])
    print(max(small([3, 40, 5])), sum(small([3, 40, 5])), list(frozenset([9])))
    print(wider(frozenset({1, 2})), wider(frozenset({"a"})))
    found = maybe(True)
    print(found is not None and "zip" in found, maybe(False))


def compared() -> None:
    one, same, live = frozenset({1, 2}), frozenset([2, 1]), {1, 2}
    print(one == same, one == live, live == one, one != frozenset({1}))
    print(frozenset({1}) < one, one <= live, one >= {1}, one > live)
    print(one.issubset([1, 2, 3]), one.issuperset({5}), one.isdisjoint({3}))
    print(one is one, hash(one) == hash(same), hash(frozenset({1, 2, 3})))
    print(hash(frozenset()), hash(frozenset({(1, 2), (3, 4)})))


def combined() -> None:
    one = frozenset({1, 2, 3})
    print(
        sorted(one | {4}), sorted(one & {1, 9}), sorted(one - {1}), sorted(one ^ {3, 4})
    )
    print(one & {1}, {1} & one, type(one | {4}).__name__, type({4} | one).__name__)
    print(one.union([8]) == {1, 2, 3, 8}, one.intersection([2]), one.difference({1, 2}))
    print(one.symmetric_difference({1, 2}), one.copy() is one, frozenset(one) is one)
    live = set(one)
    live.add(4)
    print(len(one), len(live))
    named = one
    named |= {9}
    print(
        len(one), len(named), sorted(merged([frozenset({"b"}), frozenset({"a", "b"})]))
    )


def as_keys() -> None:
    prices = {frozenset({"a", "b"}): 3, frozenset({"c"}): 4}
    print(prices[frozenset(["b", "a"])], frozenset({"d"}) in prices)
    groups = {frozenset({1}), frozenset({1, 2}), frozenset({2, 1})}
    print(len(groups), {1, 2} in groups, frozenset({5}) in groups)
    nested = frozenset({frozenset({1}), frozenset({2})})
    print(frozenset({2}) in nested, len(nested))
    rules = {Rule("a", frozenset({"x"})), Rule("a", frozenset({"x"})), Rule("b")}
    print(
        len(rules),
        Rule("b"),
        Rule("a", frozenset({"x"})) == Rule("a", frozenset({"x"})),
    )


def held() -> None:
    values: list[object] = [frozenset({1}), {1}, 1]
    print([kind(value) for value in values], values)
    print(
        values[0] == values[1],
        type(values[0]).__name__,
        hash(values[0]) == hash(frozenset({1})),
    )
    print(isinstance(UTILITIES, frozenset), isinstance(UTILITIES, set))
    frozen = frozenset({(1, "a")})
    for number, name in frozen:
        print(number, name)


class Words:
    KNOWN: frozenset[str] = frozenset({"if", "else"})

    def __init__(self, extra: frozenset[str]) -> None:
        self.all = self.KNOWN | extra


def joined[T](one: frozenset[T], other: frozenset[T]) -> frozenset[T]:
    return one | other


def of_any(value: Any, other: Any) -> None:
    print(
        value | other,
        value & other,
        value - {1},
        value == other,
        1 in value,
        len(value),
    )
    print(value.union([5]) == {1, 5}, value.copy(), type(value.union([5])).__name__)
    try:
        value.add(3)
    except AttributeError as error:
        print(error)
    try:
        print({value: 1}[other])
    except TypeError as error:
        print(error)
    names: Any = {1}
    print(type(value | names).__name__, type(names | value).__name__, value - names)
    kept = value
    value |= {9}
    print(len(kept), len(value), type(value).__name__)


def elsewhere() -> None:
    print(
        sorted(Words(frozenset(["for"])).all),
        sorted(joined(frozenset({"a"}), frozenset({"b"}))),
    )
    of_any(frozenset({1}), {1})
    of_any(frozenset({1}), frozenset({1}))
    ages = {"a": 1, "b": 2}
    print(
        sorted(ages.keys() & frozenset({"a"})),
        sorted(frozenset(ages)),
        sorted(frozenset(ages.items())),
    )
    low, high = sorted(frozenset({3, 2}))
    print(low, high, "%s" % (frozenset({1}),), str(frozenset({None})))
    either: frozenset[int] | set[int] = frozenset({1})
    print(isinstance(either, (set, frozenset)), isinstance(either, set))


reads()
compared()
combined()
as_keys()
held()
elsewhere()
