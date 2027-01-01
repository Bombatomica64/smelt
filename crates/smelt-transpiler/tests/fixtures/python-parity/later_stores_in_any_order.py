"""The type of a container of `None`s does not depend on the order of its stores."""

import json


def known_last() -> None:
    first = {key: None for key in ["a", "b"]}
    first["a"] = json.loads("[1]")
    first["b"] = 5
    print(first)


def known_first() -> None:
    second = dict.fromkeys(["a", "b"])
    second["b"] = 5
    second["a"] = json.loads('"x"')
    print(second)


def in_a_display() -> None:
    third = {"a": None}
    third["a"] = json.loads("2")
    print(third)
    items = [None for _ in "ab"]
    items.append("known")
    items.append(json.loads("[3]"))
    print(items)


def by_other_statements() -> None:
    row = dict.fromkeys(["a"])
    row.update(c="x")
    row["p"], row["q"] = 1, 2.5
    print(row)
    items = [None for _ in "ab"]
    items[1:] = ["x", "y"]
    print(items)
    words = ["a", "b"]
    words.extend(words)
    words[1:3] = words
    print(words)


known_last()
known_first()
in_a_display()
by_other_statements()
