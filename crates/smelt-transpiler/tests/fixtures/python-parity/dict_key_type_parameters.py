"""A type parameter that keys a dict: the dict is the caller's own, whatever
else the function does with the keys."""

from collections import Counter, OrderedDict, defaultdict
from typing import Any, Callable


def group[K](text: str, key: Callable[[str], K]) -> dict[K, list[str]]:
    out: dict[K, list[str]] = {}
    for letter in text:
        out.setdefault(key(letter), []).append(letter)
    return out


def put_if_less[K: (int, str)](held: dict[K, int], key: K, other: K) -> dict[K, int]:
    if key < other:
        held[key] = 5
    return held


def orders[K: (int, str)](left: K, right: K) -> dict[K, bool]:
    return {left: left < right, right: right <= left}


def prints_as_any[K](held: dict[K, int], key: K) -> str:
    keys: Any = key
    whole: Any = held
    held[key] = 9
    return f"{keys} {whole} {key!r} {key == key}"


def best[K](held: dict[K, int]) -> K:
    return max(held, key=lambda key: held[key])


def swapped[K, V](held: dict[K, V]) -> dict[V, K]:
    return {value: key for key, value in held.items()}


def adds_given[K](held: dict[K, int], give: Callable[[], K], *more: K) -> dict[K, int]:
    held[give()] = 3
    for key in more:
        held[key] = 0
    return held


def ordered[K, V](key: K, value: V, missing: K) -> list[K]:
    held: OrderedDict[K, V] = OrderedDict()
    held[key] = value
    held[missing] = value
    held.move_to_end(key)
    held.pop(missing)
    try:
        held.move_to_end(missing)
    except KeyError as error:
        print("move", error)
    try:
        del held[missing]
    except KeyError as error:
        print("del", error)
    try:
        print(held[missing])
    except KeyError as error:
        print("read", error)
    return list(held)


def listed[K, V](key: K, value: V) -> int:
    held: defaultdict[K, list[V]] = defaultdict(list)
    held[key].append(value)
    held[key].append(value)
    size = len(held.pop(key))
    try:
        held.pop(key)
    except KeyError as error:
        print("pop", error)
    return size


def total[K](keys: list[K]) -> int:
    held: Counter[K] = Counter(keys)
    held.update(keys)
    print(held.pop(keys[0]))
    return held.total()


def main() -> None:
    print(group("abA", lambda letter: letter.lower()), group("ab", lambda letter: ord(letter)))

    words = {"b": 1, "a": 2}
    numbers = {3: 1, 2: 2}
    print(put_if_less(words, "c", "d") is words, words)
    print(put_if_less(numbers, 9, 10) is numbers, numbers, put_if_less(numbers, 10, 9))
    print(orders(1, 2), orders("b", "a"), orders("10", "9"))
    print(prints_as_any(words, "x"), words, prints_as_any(numbers, 4), numbers)
    print(best(words), best(numbers), swapped({"a": 1, "b": 2}), swapped({1: "a"}))
    print(adds_given(words, lambda: "z", "y"), words, adds_given(numbers, lambda: 7), numbers)
    print(ordered("a", 1, "b"), ordered(1, "x", 2), listed(1, "x"), total(["a", "b"]), total([1]))


main()
