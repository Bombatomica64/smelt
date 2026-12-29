RULES = {"a": ("x", "y"), "b": ("z",), "c": ("x", "y", "w")}


def items(value: tuple[int, str] | list[float] | tuple[int]) -> int:
    total = 0
    for item in value:
        print(item)
        total += 1
    return total


def words(value: str | list[str]) -> list[str]:
    return [word.upper() for word in value] + sorted(value) + list(value)


seen: set[str] = {"q"}
seen.update(RULES["a"])
seen |= set(RULES["c"])
print(sorted(seen), len(RULES["b"]), "".join(RULES["c"]))
for name in RULES:
    for rule in RULES[name]:
        print(name, rule, rule in RULES["a"])
print(items((1, "a")), items([1.5, 2.5]), items((3,)))
print(words("ba"), words(["cd", "ab"]))
print(max(RULES["a"]), list(enumerate(RULES["b"])), [*RULES["a"], "end"])


def pick(names: list[str], limit: int):
    chosen: set[str] = set()
    reasons: list[str] = []
    if not names:
        return None, ["nothing"]
    for name in names[:limit]:
        chosen.add(name)
        reasons.append(f"{name} chosen")
    return chosen, reasons


names = ["b", "a"]
links: dict[str, set[str]] = {name: set() for name in names}
links["a"].add("b")
rows: list[list[int]] = [[] for _ in names]
rows[0].append(1)
print(links, rows, pick(names, 1), pick([], 1))
found, why = pick(names, 2)
if found is not None:
    print(sorted(found), why)
