from collections.abc import ItemsView, KeysView, Mapping
from dataclasses import dataclass
from typing import Any


def keys_of[K, V](d: dict[K, V]) -> KeysView[K]:
    return d.keys()


def items_of(d: Mapping[str, int]) -> ItemsView[str, int]:
    return d.items()


@dataclass
class Index:
    names: KeysView[str]
    count: int = 0


class Both:
    def __init__(self, d: dict[str, int]) -> None:
        self.d = d

    def keys(self) -> KeysView[str]:
        return self.d.keys()

    def values(self) -> list[int]:
        return list(self.d.values())


def take(view: KeysView[str] | None, other: KeysView[str] | list[str]) -> str:
    text = "none" if view is None else ",".join(view)
    if isinstance(other, list):
        return text + " list"
    return text + f" {len(other)}"


def read(value: Any) -> int:
    keys: KeysView[str] = value.keys()
    value["later"] = 1
    return len(keys)


def main() -> None:
    d = {"a": 1}
    view = keys_of(d)
    items = items_of(d)
    index = Index(d.keys())
    both = Both(d)
    d["b"] = 2
    print(
        view,
        items,
        index,
        both.keys(),
        both.values(),
        "b" in index.names,
        index.names == view,
    )
    print(take(view, ["q"]), take(None, d.keys()), read(d), read({"n": 0}))
    print(keys_of({1: 2}), keys_of({(1, 2): 3}), sorted(view | both.keys()))
    ask = lambda: len(view)
    d["c"] = 3
    print(ask(), [name.upper() for name in index.names], {k: v for k, v in items})
    while "z" not in view:
        d["z"] = 26
    print(view, list(view)[-1], view.isdisjoint(["q"]), items >= {("a", 1)})
    missing = [k for k in ("a", "nope") if k not in view]
    print(missing, *view)


main()
