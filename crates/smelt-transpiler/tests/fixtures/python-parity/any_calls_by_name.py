from collections import Counter, OrderedDict, deque
from collections.abc import Callable
from typing import Any


class Bag:
    def __init__(self) -> None:
        self.items: list[int] = [1, 2, 3]

    def take(self, count: int, start: int = 0) -> list[int]:
        return self.items[start : start + count]

    def maybe(
        self, limit: int | None, other: Any = None, last: int | None = None
    ) -> str:
        return f"{limit} {other} {last}"

    def keyed(
        self, first: int, /, second: int = 2, *, third: int, fourth: str = "d"
    ) -> str:
        return f"{first} {second} {third} {fourth}"

    def three(self, a: int, b: int, c: int) -> int:
        return a + b + c

    def none(self) -> str:
        return "none"


class Sack(Bag):
    pass


def attempt(call: Callable[[], object]) -> None:
    try:
        print(call())
    except (TypeError, AttributeError, IndexError) as error:
        print(type(error).__name__, error)


def of_a_class(a: Any) -> None:
    attempt(lambda: a.take(2))
    attempt(lambda: a.take(count=1, start=1))
    attempt(lambda: a.take(1, other=2))
    attempt(lambda: a.take(1, count=2))
    attempt(lambda: a.take(1, strt=2))
    attempt(lambda: a.take())
    attempt(lambda: a.take(1, 2, 3))
    attempt(lambda: a.maybe())
    attempt(lambda: a.maybe(None))
    attempt(lambda: a.maybe(1, None, None))
    attempt(lambda: a.maybe(1, "x", last=3))
    attempt(lambda: a.keyed(1, third=3))
    attempt(lambda: a.keyed(1, 2, 3))
    attempt(lambda: a.keyed(1, 2, 3, third=4))
    attempt(lambda: a.keyed(1))
    attempt(lambda: a.keyed(first=1, third=3))
    attempt(lambda: a.keyed(1, second=5, third=3, fourth="e"))
    attempt(lambda: a.three())
    attempt(lambda: a.three(1))
    attempt(lambda: a.three(1, c=3))
    attempt(lambda: a.none(1))
    attempt(lambda: a.none(x=1))


def of_a_text(a: Any) -> None:
    attempt(lambda: a.split(sep=",", maxsplit=1))
    attempt(lambda: a.split(separator=","))
    attempt(lambda: a.split(",", sep=","))
    attempt(lambda: a.split(",", 1, maxsplit=2))
    attempt(lambda: a.rsplit(",", maxsplit=1))
    attempt(lambda: a.splitlines(keepends=True))
    attempt(lambda: a.splitlines(keepend=True))
    attempt(lambda: a.splitlines(True, keepends=False))
    attempt(lambda: a.replace("a", "b", count=1))
    attempt(lambda: a.replace("a", new="b"))
    attempt(lambda: a.replace("a", "b", cont=1))
    attempt(lambda: a.upper(1))
    attempt(lambda: a.upper(x=1))
    attempt(lambda: a.strip(chars="a"))
    attempt(lambda: a.strip("a", "b"))
    attempt(lambda: a.join(iterable=[]))
    attempt(lambda: a.find())
    attempt(lambda: a.find(sub="a"))
    attempt(lambda: a.startswith("b", 2))
    attempt(lambda: a.startswith(("x", "b"), 2, 3))
    attempt(lambda: a.startswith("", 9))
    attempt(lambda: a.endswith("b", 0, -2))
    attempt(lambda: a.isdigit(1))
    attempt(lambda: a.zfill())
    attempt(lambda: a.append(x=1))


def of_a_list(a: Any) -> None:
    attempt(lambda: a.sort(key=None, reverse=True))
    attempt(lambda: a.sort(revers=True))
    attempt(lambda: a.sort(None))
    attempt(lambda: a.sort(key=None, reverse=True, stable=True))
    attempt(lambda: a.pop(index=0))
    attempt(lambda: a.pop(0, 1))
    attempt(lambda: a.append(object=1))
    attempt(lambda: a.append())
    attempt(lambda: a.insert(1))
    attempt(lambda: a.index())
    attempt(lambda: a.clear(1))
    attempt(lambda: a.copy(deep=True))
    print(a)


def of_a_dict(a: Any) -> None:
    attempt(lambda: a.get("a", default=1))
    attempt(lambda: a.get())
    attempt(lambda: a.pop("q", default=1))
    attempt(lambda: a.setdefault("q", default=1))
    attempt(lambda: a.keys(x=1))
    attempt(lambda: a.items(1))
    attempt(lambda: a.update({}, {}))
    attempt(lambda: a.update({"b": 2}, c=3))
    print(a)


def of_a_set(a: Any) -> None:
    attempt(lambda: a.add(elem=1))
    attempt(lambda: a.pop(1))
    attempt(lambda: a.union(others=[1]))
    attempt(lambda: a.issubset())
    print(a)


def of_a_deque(a: Any) -> None:
    attempt(lambda: a.append(x=1))
    attempt(lambda: a.rotate(n=1))
    attempt(lambda: a.rotate(1, 2))
    attempt(lambda: a.insert(-1, 7))
    attempt(lambda: a.popleft(1))
    print(a, len(a))


of_a_class(Bag())
of_a_class(Sack())
of_a_text("a,b\nc")
of_a_list([2, 3, 1])
of_a_dict({"a": 1})
of_a_dict(OrderedDict({"a": 1}))
of_a_dict(Counter({"b": 1}))
of_a_set({1})
of_a_deque(deque([1, 2, 3]))
of_a_deque(deque([1, 2], 2))
