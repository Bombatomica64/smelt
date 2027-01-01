from collections import Counter, defaultdict
from typing import Any


def item(key: Any) -> None:
    out: dict[str, int] = {}
    out[key] = 1
    print(out)


def changed(key: Any) -> None:
    out: dict[str, int] = {"1": 1, "None": 1}
    out[key] += 1
    print(out)


def appended(key: Any) -> None:
    out: dict[str, list[int]] = {"1": [], "None": []}
    out[key].append(1)
    print(out)


def display(key: Any) -> None:
    out: dict[str, int] = {key: 1}
    print(out)


def default(key: Any) -> None:
    out: dict[str, int] = {}
    out.setdefault(key, 1)
    print(out)


def default_dict(key: Any) -> None:
    out: defaultdict[str, int] = defaultdict(int)
    out[key] += 1
    print(dict(out))


def counter(key: Any) -> None:
    out: Counter[str] = Counter()
    out[key] += 1
    print(dict(out))


def added(key: Any) -> None:
    out: set[str] = set()
    out.add(key)
    print(out)


def updated(key: Any) -> None:
    out: dict[str, int] = {}
    out.update({key: 1})
    print(out)


def refused(name: str, work: Any, key: Any) -> None:
    try:
        work(key)
    except (TypeError, KeyError) as error:
        print(name, type(error).__name__, error)


for value in [1, 2.5, True, None, ("a", 1), ["a"], {"a": 1}, {"a"}]:
    for name, work in [("item", item), ("changed", changed), ("appended", appended), ("display", display), ("default", default), ("default_dict", default_dict), ("counter", counter), ("added", added), ("updated", updated)]:
        refused(name, work, value)
