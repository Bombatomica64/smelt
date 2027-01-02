"""Items of values without a static type: read by key, by place, in a loop and unpacked."""

from collections import Counter, OrderedDict, defaultdict
from typing import Any


class Shelf:
    def __init__(self) -> None:
        self.asked: list[Any] = []

    def __getitem__(self, key: Any) -> str:
        self.asked.append(key)
        return repr(key).upper()


class Pair:
    def __init__(self, left: Any, right: Any) -> None:
        self.left = left
        self.right = right


def untyped(value: Any) -> Any:
    return value


def item(held: Any, key: Any) -> str:
    try:
        return repr(held[key])
    except (KeyError, IndexError, TypeError, AttributeError) as error:
        return f"{type(error).__name__}: {error}"


def asked(held: Any, key: Any) -> str:
    try:
        return f"{held.get(key)!r} {held.get(key, 'none')!r}"
    except (TypeError, AttributeError) as error:
        return f"{type(error).__name__}: {error}"


def typed(row: dict[str, Any], key: str) -> str:
    try:
        return f"{row[key]!r} {row.get(key)!r} {row.get(key, 0)!r}"
    except KeyError as error:
        return f"KeyError: {error} {row.get(key)!r} {row.get(key, 0)!r}"


def walked(held: Any) -> list[Any]:
    return [entry for entry in held]


def told(value: Any) -> str:
    return f"{value is None} {value is not None}"


def told_row(row: dict[str, Any] | None, rows: list[Any] | None, pair: Pair | None) -> str:
    return f"{row is None} {row is not None} {rows is None} {pair is not None}"


def main() -> None:
    counted = Counter("hello")
    grouped: defaultdict[Any, list[int]] = defaultdict(list)
    grouped["a"].append(1)
    ordered = OrderedDict([("b", 2), ("a", 1)])
    helds: list[Any] = [
        {"a": 1, "b": None},
        {1: "one", 2: "two"},
        {(1, 2): "pair", "a": "text", None: "none"},
        [10, 20, 30],
        ["x", None, 2.5],
        (1, "two", None),
        "héllo",
        range(3, 30, 4),
        Shelf(),
        counted,
        grouped,
        ordered,
        5,
        None,
    ]
    keys: list[Any] = ["a", "b", "z", 1, 1.0, True, -1, 7, None, (1, 2), [1]]
    for held in helds:
        for key in keys:
            print(type(held).__name__, repr(key), "|", item(held, key), "|", asked(held, key))
    print(dict(grouped), dict(counted))

    row: dict[str, Any] = {"a": [1, 2], "n": None, "é": "è"}
    for name in ["a", "n", "é", "z"]:
        print(name, typed(row, name))
    # Another name of the same dictionary stores a key of another type.
    other: Any = untyped(row)
    other[5] = "five"
    other["late"] = {"deep": {"deeper": [0, {"end": "here"}]}}
    for name in ["a", "n", "é", "z", "late"]:
        print(name, typed(row, name))
    print(other["late"]["deep"]["deeper"][1]["end"], other[5], other.get(5), other.get(5.0))
    other["a"].append("three")
    print(other["a"], other["a"][2], row["a"][-1])

    numbers = [1, 2, 3]
    loose: Any = untyped(numbers)
    loose.append("four")
    print(walked(loose), walked(numbers), item(loose, 3), item(loose, -1), item(loose, 4))
    loose.pop()
    print(walked(loose), numbers)

    # A list is read as it is at each step.
    growing: Any = untyped([1, 2, 3])
    for entry in growing:
        if isinstance(entry, int) and entry < 6:
            growing.append(entry + 3)
    print(growing)
    shrinking: Any = untyped(["a", "b", "c", "d"])
    for entry in shrinking:
        print(entry, end=" ")
        shrinking.remove(entry)
    print(shrinking)
    changing: Any = untyped([1, 2, 3, 4])
    for entry in changing:
        if entry == 2:
            changing[2] = "changed"
        print(entry, end=" ")
    print()
    table: Any = untyped({"a": 1, "b": 2})
    try:
        for entry in table:
            table[entry + "!"] = 0
    except RuntimeError as error:
        print("RuntimeError:", error)
    print([walked(held) for held in [(1, None), "né", {"k": 1}, range(2), {"only"}]])

    rows: Any = untyped([[1, "a"], (2, "b"), ["c", None], "de", {"f": 1, "g": 2}])
    for left, right in rows:
        print(left, right, end="; ")
    print()
    for wrong in [[1], (1, 2, 3), "x", 5, None]:
        given = untyped(wrong)
        try:
            first, second = given
            print(first, second)
        except (TypeError, ValueError) as error:
            print(type(error).__name__, error)

    empties: list[Any] = [None, 0, "", [], {}, False, (), "None", Pair(None, None)]
    print([told(value) for value in empties])
    print(told_row(None, None, None), "|", told_row({}, [], Pair(1, None)), "|", told_row({"a": None}, [None], None))
    held_pair = Pair(None, {"a": None})
    print(held_pair.left is None, held_pair.right is None, held_pair.right["a"] is None, held_pair.right.get("b") is None)


main()
