"""An empty display takes its item type from the value written beside it."""


class Engine:
    def __init__(self, power: int) -> None:
        self.power = power


def pick(done: bool, items: list[int]) -> list[int]:
    found = [] if done else items
    found.append(7)
    return found


def chosen(done: bool, names: dict[str, list[int]]) -> int:
    named = {} if done else names
    return len(named)


def after(done: bool, items: list[str] | None) -> int:
    kept = [] if done else items
    return -1 if kept is None else len(kept)


def power(done: bool) -> int:
    engines = [] if done else [Engine(3)]
    engines.append(Engine(4))
    return engines[0].power + len(engines)


e = 1
flag = e > 0
print([] if flag else [e], [e] if flag else [], [] if not flag else [e])
print({} if flag else {"a": e}, {} if not flag else {"a": e})
print(([], 1) if flag else ([e], 2), ([], 1) if not flag else ([e], 2))
print([[]] if flag else [[e]], {"k": []} if flag else {"k": [e]})
print([([], 1), ([e], 2)], [[], [e]], [[e], []])

# `or` and `and` give one of their operands.
items = [e]
nothing: list[int] = []
print(items or [], nothing or [], [] or items, items and [], nothing and [])
names = {"a": [e]}
print(names or {}, {} or names)

# What is chosen is the list itself, or a new one.
shared = [1, 2]
print(pick(True, shared), shared, pick(False, shared), shared)
print(chosen(True, names), chosen(False, names))
print(after(True, ["x"]), after(False, ["x"]), after(False, None))
print(power(True), power(False))
