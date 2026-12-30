"""Lists inside dictionaries, dataclasses and lists, and what is made of them."""

from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence
from dataclasses import dataclass, field
from enum import StrEnum


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


def count(names: list[str]) -> dict[str, int]:
    found: dict[str, int] = {}
    for name in names:
        found[name] = found.get(name, 0) + 1
    return found


def group(names: Iterable[str]) -> dict[str, list[str]]:
    groups: dict[str, list[str]] = {}
    for name in names:
        groups.setdefault(name[0], []).append(name)
    return groups


def unique(names: Sequence[str]) -> set[str]:
    return set(names)


def each(names: Sequence[str]) -> Iterator[str]:
    yield from names


def first[T](items: list[T]) -> T:
    return items[0]


def swap(pair: tuple[str, str]) -> tuple[str, str]:
    left, right = pair
    return right, left


@dataclass
class Bag:
    names: list[str] = field(default_factory=list)
    by_name: dict[str, list[str]] = field(default_factory=dict)

    def add(self, name: str) -> None:
        self.names.append(name)
        self.by_name.setdefault(name, []).append(name)


def show(table: Mapping[str, Sequence[str]]) -> None:
    for key, values in table.items():
        print(repr(key), values)


names = [Color.RED, "x", Color.BLUE, Color.RED]
texts: list[str] = [Color.RED, "x"]
texts += [Color.BLUE]
print(count(texts), texts)
print(group(texts))
print(sorted(unique(texts)))
print(list(each(texts)))
print(repr(first(texts)))
print(swap((Color.RED, "b")))
bag = Bag()
bag.add(Color.RED)
bag.add("z")
print(bag)
show(bag.by_name)
alias = bag.names
alias.append(Color.BLUE)
print(bag.names, alias[1:], alias[::-1], alias * 2, alias + ["q"])
print({k: v for k, v in bag.by_name.items()})
print([isinstance(n, Color) for n in alias], Color.RED in alias, alias.index("z"))
nested: list[list[str]] = [[Color.RED], ["a"]]
nested[1].append(Color.BLUE)
inner = nested[1]
inner.append("last")
print(nested, inner)
print(alias.pop(), alias)
keyed = {Color.RED: "a", "k": Color.BLUE}
print(keyed)
print(max(texts), min(texts), "-".join(texts))
