from collections import Counter, OrderedDict, defaultdict, deque
from collections.abc import (
    Collection,
    Iterable,
    Mapping,
    MutableMapping,
    MutableSequence,
    Sequence,
    Set,
)


class Summed:
    def __init__(self, items: Iterable[int]) -> None:
        self.items = items

    def total(self) -> int:
        return sum(self.items)


def shared_set() -> None:
    s = {1}
    h = Summed(s)
    s.add(5)
    print(h.total(), h.items, h.items is s)


class Searched:
    def __init__(self, items: Collection[int]) -> None:
        self.items = items

    def has(self, x: int) -> bool:
        return x in self.items


def several_containers() -> None:
    xs = [1, 2]
    d = {3: "a"}
    hs = [Searched(xs), Searched(d.keys()), Searched((7,)), Searched(range(4))]
    xs.append(9)
    d[4] = "b"
    print([(h.items, len(h.items), h.has(9), h.has(4)) for h in hs], hs[0].items is xs)


class Shown:
    def __init__(self, items: Iterable[str]) -> None:
        self.items: Iterable[str] = items


def view_of_keys() -> None:
    d = {"a": 1}
    h = Shown(d.keys())
    d["b"] = 2
    print(list(h.items), h.items)


class Viewing:
    def __init__(self, d: dict[str, int]) -> None:
        self.keys: Iterable[str] = d.keys()


def view_made_inside() -> None:
    d = {"a": 1}
    h = Viewing(d)
    d["b"] = 2
    print(h.keys)


class Walked:
    def __init__(self, items: Iterable[int]) -> None:
        self.items = items


def changed_meanwhile() -> None:
    d = {1: 1}
    for h in [Walked(d.keys()), Walked(deque([1]))]:
        try:
            for x in h.items:
                d[x + 1] = 1
        except RuntimeError as e:
            print(e)
        print(h.items)


class Drained:
    def __init__(self, items: Iterable[int]) -> None:
        self.items = items


def count(n: int) -> Iterable[int]:
    for i in range(n):
        print("step", i)
        yield i


def generators() -> None:
    for h in [
        Drained([1, 2]),
        Drained(x * 2 for x in range(3)),
        Drained(count(2)),
        Drained(iter({7})),
    ]:
        print(list(h.items), sum(h.items))


class Env:
    def __init__(self, m: Mapping[str, int]) -> None:
        self.m = m

    def get(self, k: str) -> int:
        return self.m.get(k, 0) + self.m["a"]


def mappings() -> None:
    o = OrderedDict([("a", 1)])
    d = {"a": 2}
    es = [Env(d), Env(o), Env(Counter("aab"))]
    d["b"] = 7
    print([(e.m, e.get("b"), list(e.m.items())) for e in es])


class Extra:
    def __init__(self, extra: Mapping[str, int] | None = None) -> None:
        self.extra: Mapping[str, int] = extra or {}


def mapping_or_empty() -> None:
    print(Extra(OrderedDict([("z", 1)])).extra)
    print(Extra({"b": 1}).extra, Extra().extra)


class Config:
    defaults: Mapping[str, int] = {"a": 1}

    def __init__(
        self, extra: Mapping[str, int] | None = None, tags: Set[str] = frozenset()
    ) -> None:
        self.extra: Mapping[str, int] = extra or {}
        self.tags = tags

    def get(self, key: str) -> int:
        return self.extra.get(key, self.defaults.get(key, 0))

    @property
    def names(self) -> Collection[str]:
        return self.extra.keys() if self.extra else ()

    def with_tags(self, tags: Set[str]) -> "Config":
        return Config(self.extra, tags | self.tags)


class Stack:
    def __init__(self) -> None:
        self.items: MutableSequence[int] = []
        self.seen: MutableMapping[int, int] = defaultdict(int)

    def push(self, n: int) -> None:
        self.items.append(n)
        self.seen[n] += 1

    def swap(self) -> None:
        self.items = deque(self.items)


def rows(kind: str) -> Sequence[str]:
    match kind:
        case "list":
            return ["a", "b"]
        case "tuple":
            return ("a", "b", "c")
        case _:
            return kind


def configuration() -> None:
    config = Config({"b": 2}, {"x"})
    print(
        config.get("a"),
        config.get("b"),
        config.names,
        config.tags,
        Config().names,
        Config().tags,
        Config().extra,
    )
    print(Config(OrderedDict([("z", 1)])).extra, sorted(config.with_tags({"y"}).tags))
    stack = Stack()
    stack.push(3)
    stack.push(3)
    print(stack.items, stack.seen)
    stack.swap()
    stack.push(4)
    print(stack.items, stack.seen, stack.items[0], len(stack.items))
    for kind in ["list", "tuple", "word"]:
        found = rows(kind)
        print(found, found[0], found[1:], len(found), "a" in found, list(found))
    first: Iterable[str] = rows("list")
    for name in first:
        print(name)
    first = {n: 1 for n in first}
    print(first, "/".join(first))


shared_set()
several_containers()
view_of_keys()
view_made_inside()
changed_meanwhile()
generators()
mappings()
mapping_or_empty()
configuration()
