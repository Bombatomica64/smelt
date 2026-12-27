"""A dict asked for a key only running tells the type of."""


def counts(key: object, held: dict[str, int]) -> bool:
    return key in held


def numbers(key: object, held: dict[int, str]) -> bool:
    return key not in held


def pairs(key: object, held: dict[tuple[int, str], int]) -> bool:
    return key in held


def shown(value: object) -> str:
    return str(value)


print(
    counts("a", {"a": 1}),
    counts("b", {"a": 1}),
    counts(3, {"a": 1}),
    counts(None, {"a": 1}),
)
print(
    numbers(1, {1: "x"}),
    numbers(True, {1: "x"}),
    numbers(1.0, {1: "x"}),
    numbers(1.5, {1: "x"}),
    numbers("1", {1: "x"}),
)
print(
    pairs((1, "a"), {(1, "a"): 1}),
    pairs((1, 2), {(1, "a"): 1}),
    pairs(1, {(1, "a"): 1}),
)

# A program with values of unknown type reads the items of its dicts as any.
held: dict[int, str] = {1: "a", 2: "b"}
points: dict[tuple[int, int], int] = {(1, 2): 3}
flags: dict[bool, int] = {True: 1}
print(list(held.values()), list(held.keys()), list(held.items()), "a" in held.values())
print(
    list(points.values()),
    list(points),
    list(points.items()),
    list(flags.values()),
    shown(3),
)
