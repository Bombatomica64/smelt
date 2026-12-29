def step(state: list[int]) -> str:
    match state:
        case [x, y] if x > y:
            state.append(9)
            return f"down {x} {y} {state}"
        case [x, *rest] if (total := sum(rest)) > 3:
            return f"rest {total} {rest}"
        case [x, _] | [x, _, _]:
            return f"x {x}"
        case _:
            return "no"


def failed_guard(value: tuple[int, int]) -> str:
    match value:
        case (a, b) if a == b:
            return "same"
        case (0, b):
            return f"zero {b} {a}"
    return f"after {a} {b}"


def literal(value: str | int | tuple[str, int]) -> str:
    match value:
        case "a" | "b" | 1:
            return "listed"
        case ("a" | "b", 1 | 2 as n):
            return f"pair {n}"
        case (str() as s, int()):
            return f"any {s}"
        case -1:
            return "minus"
        case _:
            return "none"


def rest(value: list[str]) -> list[str]:
    match value:
        case ["x", *others]:
            others.append("new")
            return others
        case [*every]:
            return every
    return []


def alias(value: list[int] | None) -> int:
    match value:
        case [] | None:
            return 0
        case [n]:
            return n
        case [_, *_] as whole:
            return len(whole)
    return -1


print(step([2, 1]), step([1, 2, 3]), step([1, 2]), step([1, 1, 1]), step([]))
print(failed_guard((1, 1)), failed_guard((0, 2)), failed_guard((3, 4)))
print([literal(v) for v in ("a", 1, True, ("b", 2), ("a", 3), ("c", 1), -1, "z")])
data = ["x", "y"]
print(rest(data), data, rest(["q"]))
print(alias(None), alias([]), alias([5]), alias([1, 2, 3]))


def size(value: str | None, other: int) -> str:
    match other:
        case 1 if value is not None:
            return value.upper()
        case n if (half := n // 2) > 3 and value:
            return f"{half} {value.lower()}"
        case _:
            return "none"


def wide(value: list[int] | tuple[int, int] | str) -> str:
    match value:
        case [1, *_] as whole:
            return f"{whole!r} {len(whole)}"
        case [_, _] as pair:
            return f"pair {pair}"
        case _:
            return "other"


print(size("a", 1), size(None, 1), size("B", 9), size("", 9), size("B", 2))
print(wide([1, 2, 3]), wide((1, 5)), wide([4, 5]), wide((6, 7)), wide("ab"), wide([]))
