from collections import Counter, OrderedDict, defaultdict, deque
from dataclasses import dataclass


@dataclass
class Row:
    name: str
    size: int


rows = [Row("a", 1), Row("b", 2), Row("a", 3)]
seen = set()
log = []


def note(text: str) -> None:
    log.append(text)


def by_name() -> dict[str, list[int]]:
    groups = {}
    for row in rows:
        groups.setdefault(row.name, []).append(row.size)
    return groups


def sums() -> None:
    totals = defaultdict(int)
    listed = defaultdict(list)
    counted = defaultdict(Counter)
    made = {}
    for row in rows:
        totals[row.name] += row.size
        listed[row.name].append(row)
        counted[row.name][row.size] += 1
        made[row.name] = []
        made[row.name].append(row.size)
    print(dict(totals), listed["a"], counted, made)


def queues() -> None:
    queue = deque()
    queue.append((1, "a"))
    queue.appendleft((0, "z"))
    order = OrderedDict()
    order["x"] = 1.5
    names = list()
    names.extend(row.name for row in rows)
    names += ["last"]
    copy = dict()
    copy.update(by_name())
    print(queue, order, names, copy)


def assorted() -> None:
    items = []
    items.append(1)
    items.append("a")
    items.insert(0, None)
    nothing = []
    print(items, nothing, len(nothing))
    for item in items:
        print(item)


def shadow() -> None:
    items = []

    def inner() -> None:
        items = []
        items.append("text")
        print(items)

    def outer() -> None:
        items.append(2.5)

    inner()
    outer()
    print(items, items[0] - 1)


for row in rows:
    seen.add(row.name)
    note(row.name * 2)
print(sorted(seen), log, by_name())
sums()
queues()
assorted()
shadow()


def reused(flag: bool) -> None:
    items = []
    if flag:
        items.append(1)
    print(items)
    items = [2, 3]
    print(items)


def given(target: list[str]) -> list[str]:
    target.append("z")
    return target


def passed() -> None:
    names = []
    given(names)
    names.append("b")
    print(names)


def returned(flag: bool) -> list[int]:
    out = []
    if flag:
        return out
    for i in range(2):
        out.append(i)
    return out


def floats() -> list[float]:
    out = []
    out.append(1.5)
    out.append(2.5)
    return out


def optional(names: list[str | None]) -> list[str | None]:
    out = []
    for name in names:
        out.append(name)
    return out


def counts(words: list[str]) -> dict[str, int]:
    seen = {}
    for word in words:
        seen[word] = seen.get(word, 0) + 1
    return seen


def nested() -> None:
    tree = {}
    tree["a"] = {}
    tree["a"]["b"] = 1
    grid = []
    for y in range(2):
        row = []
        for x in range(2):
            row.append(x * y)
        grid.append(row)
    print(tree, grid)


def grouped(words: list[str]) -> None:
    by = defaultdict(set)
    size = Counter()
    for word in words:
        by[len(word)].add(word)
        size[len(word)] += 1
    print({k: sorted(v) for k, v in by.items()}, size.most_common(1))


def stack() -> None:
    todo = []
    todo.append(("a", 1))
    while todo:
        name, depth = todo.pop()
        print(name, depth)
        if depth < 3:
            todo.append((name + "b", depth + 1))


reused(True)
reused(False)
passed()
print(
    returned(True),
    returned(False),
    floats(),
    optional(["a", None]),
    counts(["a", "b", "a"]),
)
nested()
grouped(["a", "bb", "c"])
stack()
