"""Typed containers given where a container of any values is taken."""

from typing import Any


def put(row: dict) -> None:
    row["k"] = 1


def lists(rows: list) -> None:
    rows.append("z")


def nested(rows: list[dict]) -> None:
    rows[0]["q"] = 5
    rows.append({"n": None})


def maybe(rows: list | None, groups: dict[str, list[Any]]) -> None:
    if rows is not None:
        rows.append(None)
    groups["a"].append("more")
    groups["new"] = [1.5]


def joined[T](one: set[T], other: set[T]) -> set[T]:
    return one | other


def twice[T](items: list[T]) -> list[T]:
    return items + items


def run() -> None:
    one = {"a": "x"}
    put(one)
    print(one)
    a: Any = one
    put(a)
    print(one)
    many = [1]
    b: Any = many
    lists(b)
    lists(many)
    print(many, len(many))
    maybe(many, {"a": []})
    groups = {"a": [1]}
    maybe(None, groups)
    print(many[-1], groups)
    deep = [{"a": "x"}]
    c: Any = deep
    nested(c)
    nested(deep)
    print(deep, len(deep))
    ones = {1}
    d: Any = ones
    d.add("x")
    print(len(joined(ones, {2})), "x" in d, twice(many))


run()
