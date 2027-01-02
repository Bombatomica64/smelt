"""Containers made with empty ones in them, which later stores fill."""

GROUPS = {"a": [], "b": []}


def add(name: str, value: int) -> None:
    GROUPS[name].append(value)


def total() -> int:
    return sum(len(held) for held in GROUPS.values())


class Store:
    def __init__(self) -> None:
        self.groups = {"a": [], "b": []}

    def add(self, name: str, value: int) -> None:
        self.groups[name].append(value)


def parse(text: str) -> dict[str, list[str]]:
    out = {"odd": [], "even": []}
    for i, word in enumerate(text.split()):
        out["odd" if i % 2 else "even"].append(word)
    return out


def under_keys(names: list[str]) -> None:
    made = {n: [] for n in names}
    for n in names:
        made[n].append(len(n))
    print(made)
    shared = dict.fromkeys(names, [])
    shared[names[0]].append(3)
    print(shared)
    rows = [[] for _ in names]
    rows[0].append("x")
    print(rows)
    grid = [[], []]
    grid[1].append(1.5)
    print(grid)
    groups = {"p": [], "q": [1]}
    groups["p"].append(3)
    print(groups)
    sets = {"a": set(), "b": set()}
    sets["a"].add("z")
    print(sets)
    deep = {"a": {"b": []}}
    deep["a"]["b"].append(2)
    print(deep)
    counts = {"a": {}}
    counts["a"]["k"] = 1
    print(counts)
    pair = {"ok": [], "bad": []}
    for n in names:
        pair["ok" if n == "aa" else "bad"].append(n)
    print(pair)
    looped = {"a": [], "b": []}
    for key, items in looped.items():
        items.append(key)
    print(looped)


def by_names(names: list[str]) -> None:
    groups = {"p": [], "q": []}
    bucket = groups["p"]
    bucket.append(3)
    print(groups)
    rows = [[] for _ in names]
    for row in rows:
        row.append("x")
    print(rows)
    by_size = {}
    for n in names:
        by_size[len(n)] = []
    for size, held in by_size.items():
        held.append(size * 2)
    print(by_size)
    table = {"a": {}, "b": {}}
    for side in table:
        table[side]["n"] = len(side)
    for cells in table.values():
        cells["m"] = 0
    print(table)
    wide = {"a": [], "b": [1]}
    wide["a"].append("x")
    wide["b"].append(2)
    print(wide)


def by_other_stores() -> None:
    first = {"k": []}
    first["k"] += [1, 2]
    print(first)
    late = {"k": []}
    late["j"] = ["x"]
    print(late)
    pairs = [[], [(1, "a")]]
    pairs[0].append((2, "b"))
    print(pairs)
    rows = [[]]
    rows.append([1])
    rows.append([])
    print(rows)
    sides = {"a": [], "b": [1]}
    print(sides)
    nums = {"a": {}}
    nums["a"]["x"] = 1
    nums["a"]["x"] += 2
    nums["b"] = {}
    print(nums)


under_keys(["aa", "b"])
by_names(["aa", "b"])
by_other_stores()
print(parse("a b c"))
s = Store()
s.add("a", 1)
print(s.groups)
add("a", 1)
add("b", 2)
print(GROUPS, total())
