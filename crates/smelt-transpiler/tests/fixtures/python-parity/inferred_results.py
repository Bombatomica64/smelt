def select(changed: list[str], dependents: dict[str, set[str]]):
    if not changed:
        return None, "nothing"
    return sorted(dependents[changed[0]]), None


def pick(n: int):
    if n > 1:
        return n
    return "small"


def shout(text: str):
    print(text)


class Box:
    def size(self):
        return 3


def main() -> None:
    chosen, reason = select(["a"], {"a": {"y", "x"}})
    print(chosen, reason, select([], {}))
    print(pick(1), pick(3))
    shout("hi")
    print(Box().size() + 1)


main()


def annotated(n: int) -> tuple[int, str] | tuple[None, str] | tuple[str, None]:
    if n == 0:
        return None, "zero"
    if n == 1:
        return "one", None
    return n, "many"


def listed(n: int) -> tuple[int | None, list[str]] | str:
    if n > 2:
        return "large"
    if n == 2:
        return n, ["a"]
    return None, []


def loop() -> None:
    for item in range(3):
        number, text = annotated(item)
        print(number, text, isinstance(number, int))
        if text is not None:
            print(text.upper())
    print(listed(1), listed(2), listed(3))
    a, (b, c) = 1, annotated(5)
    print(a, b, c)


loop()


def first_of(x: bool):
    if x:
        return "all", [1]
    return ("some" if x else "none"), [2]


def second_of(x: bool):
    return ("some" if x else "none"), [2]


def only(x: bool):
    return "some" if x else "none"


print(first_of(True), first_of(False), second_of(True), only(False))


RULES = {"docs/": ("a", "b"), "x.toml": ("c",)}
IGNORED = ("README.md",)


def covers(path: str, entry: str) -> bool:
    return path.startswith(entry) if entry.endswith("/") else path == entry


def selected_from(
    changed: list[str], directories: dict[str, str], dependents: dict[str, set[str]]
):
    seeds: set[str] = set()
    reasons: list[str] = []
    for path in changed:
        rule = next((entry for entry in RULES if covers(path, entry)), None)
        if rule is not None:
            seeds.update(RULES[rule])
            continue
        if any(covers(path, entry) for entry in IGNORED):
            continue
        reasons.append(f"{path} is outside every workspace member")
    if reasons:
        return "all", sorted(directories), reasons
    selected = set(seeds)
    pending = list(seeds)
    while pending:
        for dependent in dependents[pending.pop()]:
            if dependent not in selected:
                selected.add(dependent)
                pending.append(dependent)
    return ("some" if selected else "none"), sorted(selected), reasons


members = ["a", "b", "c", "d"]
dependents: dict[str, set[str]] = {name: set() for name in members}
dependents["c"].add("d")
where = {name: name for name in members}
mode, packages, why = selected_from(["docs/x", "README.md"], where, dependents)
print(
    mode,
    packages,
    why,
    selected_from(["x.toml"], where, dependents),
    selected_from(["y"], where, dependents),
    selected_from([], where, dependents),
)
