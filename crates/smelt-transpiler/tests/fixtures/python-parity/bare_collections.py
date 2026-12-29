import json
from collections import Counter, OrderedDict, defaultdict, deque
from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence


def grow(names: list) -> None:
    names.append("new")


def fill(table: dict) -> None:
    table["k"] = 5


def widths(items: Iterable) -> int:
    return sum(len(str(item)) for item in items)


def second(row: tuple) -> object:
    return row[1]


def tally(count: Counter) -> int:
    return sum(count.values())


def keys(table: Mapping) -> list[str]:
    return [str(key) for key in table]


def last(items: Sequence) -> object:
    return items[-1]


def members(found: set) -> list:
    return sorted(found)


def ends(queue: deque) -> object:
    return queue[0]


class Book:
    def __init__(self) -> None:
        self.totals: dict[str, Counter] = {}
        self.uses: dict[str, Counter] = defaultdict(Counter)
        self.code: Counter = Counter()
        self.places: dict[str, list[dict]] = defaultdict(list)

    def add(self, name: str, row: dict) -> None:
        self.totals[name] = totals = Counter()
        totals[row["kind"]] += row["n"]
        self.uses[row["kind"]][name] += row["n"]
        self.code[name] += 1
        self.places[name].append(row)


names: list = ["a"]
grow(names)
print(names)
table: dict = {"a": 1}
fill(table)
print(table, keys(table), widths(names), second(("a", 2)), last(names), last((1, 2)))
count: Counter = Counter("abca")
print(tally(count), members({3, 1, 2}), ends(deque([4, 5])))
mixed: list = [1, "a", None]
grow(mixed)
print(mixed, len(mixed))
book = Book()
book.add("lib", {"kind": "x", "n": 2})
book.add("lib", {"kind": "y", "n": 3})
print(book.totals, dict(book.uses), book.code, book.places["lib"])
print(
    book.uses["x"]["lib"] + 1,
    sorted(book.uses, key=lambda kind: -book.uses[kind]["lib"]),
)


def one(m: dict) -> int:
    return len(m["a"]["b"])


def two(m: list) -> int:
    return len(m[0]["b"])


def three(m: dict) -> str:
    out = ""
    for k, v in m.items():
        out += f"{k}{v['b']}"
    return out


def four(m: dict) -> str:
    p = m["a"]
    return p["b"]


print(
    one({"a": {"b": "xyz"}}),
    two([{"b": "x"}]),
    three({"a": {"b": 1}}),
    three({1: {"b": 2}}),
    four({"a": {"b": "r"}}),
)


def total(metadata: dict) -> int:
    count = 0
    for package in metadata["packages"]:
        count += len(package["name"])
    return count


def graph(metadata: dict) -> dict[str, str]:
    members = {p["name"]: p for p in metadata["packages"]}
    return {name: p["dir"] for name, p in members.items()}


def loaded() -> None:
    data = json.loads(
        '{"packages": [{"name": "a", "dir": "x"}, {"name": "bc", "dir": "y"}]}'
    )
    print(total(data), graph(data), total({"packages": [{"name": "zzz"}]}))


loaded()
