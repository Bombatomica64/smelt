"""A container of a type parameter: what only stores, moves or removes its
items asks nothing of them, and what compares or hashes them asks the type."""

from collections import Counter, OrderedDict, defaultdict, deque
from typing import Any, Callable


def changes_a_set[T](seen: set[T], first: T, second: T) -> bool:
    seen.add(first)
    seen.add(second)
    seen.discard(second)
    return first in seen and second not in seen


def merges_sets[T](seen: set[T], other: set[T]) -> bool:
    seen.update(other)
    seen |= other
    return other <= seen


def empties_a_set[T](seen: set[T]) -> int:
    seen.clear()
    return len(seen)


def grows_a_list[T](items: list[T], extra: list[T], one: T) -> None:
    items.append(one)
    items.extend(extra)
    items.insert(0, one)
    items[1:2] = extra


def moves_in_a_list[T](items: list[T], one: T) -> None:
    items.reverse()
    items[0] = one
    items.pop()
    del items[1]


def empties_a_list[T](items: list[T]) -> int:
    items.clear()
    return len(items)


def looks_in_a_list[T](items: list[T], one: T) -> tuple[int, int, bool]:
    return items.index(one), items.count(one), one in items


def sorts_by[T](items: list[T], size: Callable[[T], int]) -> None:
    items.sort(key=size)


def changes_a_dict[V](held: dict[str, V], other: dict[str, V], value: V) -> V:
    held["own"] = value
    held.update(other)
    del held["gone"]
    return held.setdefault("late", value)


def changes_a_default_dict[V](held: defaultdict[str, V], value: V) -> bool:
    held["own"] = value
    return "own" in held


def changes_an_ordered_dict[V](held: OrderedDict[str, V], value: V) -> None:
    held["own"] = value
    held.move_to_end("own", last=False)


def counts[K](found: Counter[K], keys: list[K], one: K) -> tuple[int, int, int]:
    found.update(keys)
    return found[one], found.total(), len(Counter(keys))


def changes_a_deque[T](held: deque[T], extra: list[T], one: T) -> int:
    held.append(one)
    held.appendleft(one)
    held.extend(extra)
    held.rotate(1)
    held.pop()
    return held.count(one)


def round_trip[T](value: T) -> T:
    carried: Any = value
    back: T = carried
    return back


def main() -> None:
    one = [1]
    two = [2]
    three = [3]

    seen = {"a"}
    print(changes_a_set(seen, "b", "c"), sorted(seen))
    print(merges_sets(seen, {"d"}), sorted(seen))
    print(empties_a_set(seen), seen)

    items: list[list[int]] = [[0]]
    grows_a_list(items, [two, three], one)
    print(items)
    items[0].append(10)
    items[1].append(11)
    print(one, two, items[0] is one, items[1] is two)
    moves_in_a_list(items, three)
    print(items, items[0] is three)
    print(looks_in_a_list(items, three))
    print(looks_in_a_list([1.5, 2.5, 1.5], 1.5))
    by_length = [one, three, two]
    sorts_by(by_length, len)
    print(by_length, by_length[0] is three)
    print(empties_a_list(items), items)

    held = {"gone": one}
    late = changes_a_dict(held, {"other": three}, two)
    print(held, late is two, held["own"] is two, held["other"] is three)

    defaults: defaultdict[str, list[int]] = defaultdict(list)
    print(changes_a_default_dict(defaults, one), defaults["own"] is one, defaults["new"])

    ordered = OrderedDict([("first", two)])
    changes_an_ordered_dict(ordered, one)
    print(list(ordered), ordered["own"] is one)

    print(counts(Counter(["a"]), ["a", "b", "a"], "a"))

    line = deque([two])
    print(changes_a_deque(line, [three], one), list(line), line[0] is one)

    print(round_trip(one) is one, round_trip("text"), round_trip(3))


main()
