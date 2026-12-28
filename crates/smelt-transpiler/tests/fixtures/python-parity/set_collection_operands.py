def entries() -> list[str]:
    print("evaluated")
    return ["b", "b", "c"]


rules: dict[str, tuple[str, ...]] = {"short": ("a",), "long": ("a", "b")}
values: set[str] = set()
alias = values
values.update(rules["long"])
print(sorted(alias))
values.update(entries())
print(sorted(alias))
print(sorted(values.union("cdd")))
print(sorted(values.intersection({"b": 1, "d": 2})))
print(values.isdisjoint(["d"]), values.issubset("abcd"), values.issuperset(("a", "b")))
values.difference_update(["a"])
values.symmetric_difference_update(("c", "d", "d"))
values.intersection_update({"b": 1})
print(sorted(alias))


def grouped(names: list[str]) -> None:
    groups: dict[str, set[str]] = {name: set() for name in names}
    groups["a"].add("one")
    print(sorted(groups["a"]), sorted(groups["b"]))


grouped(["a", "b"])
