"""Displays that hold something and are given values of other types later."""


def report(name: str, count: int) -> dict:
    """A dict given a dict and `None` later."""
    found = {"name": name, "count": count, "parts": [1, 2.5, None]}
    if count:
        found["more"] = {"yes": True}
    found["nothing"] = None
    return found


def statuses(library: str, reason: str | None) -> dict[str, object]:
    """A dict of texts given numbers and lists."""
    result = {"library": library}
    result["reason"] = reason
    if reason is None:
        result["changed"] = 3
        return result
    result.update({"ratio": 0.5})
    result.setdefault("names", ["a"])
    return result


def lists() -> None:
    """A list and a set."""
    items = [1]
    items.append("two")
    items.insert(0, None)
    items.extend([2.5, 3])
    print(items, len(items))
    for item in items:
        if isinstance(item, str):
            print(item.upper())
    tags = {"a"}
    tags.add(4)
    print(sorted(str(tag) for tag in tags))


def keys() -> None:
    """Keys of another type."""
    table = {"a": 1}
    table[2] = 3
    print(table, table["a"] + 1)


def sums() -> None:
    """Values changed in place."""
    sizes = {"a": 1, "b": 2}
    sizes["a"] += 2
    sizes["b"] += 1
    print(sizes)
    words = {"a": "x"}
    words["a"] *= 3
    print(words["a"].upper())


def same() -> None:
    """Nothing of another type: the values stay `int`s."""
    counts = {"a": 1}
    counts["b"] = 2
    counts["c"] = True
    print(counts["a"] + counts["b"], counts)


SEEN = {"start": 0}


def see(name: str) -> None:
    """A store from a function into the module's dict."""
    SEEN[name] = len(name)


SEEN["text"] = "module"


print(report("a", 0), report("b", 2))
print(statuses("x", None), statuses("y", "late"))
lists()
keys()
sums()
same()
see("k")
print(SEEN)
