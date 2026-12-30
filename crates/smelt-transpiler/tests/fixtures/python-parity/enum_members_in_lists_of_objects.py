"""A list shared by an object, its base class and the module."""

from enum import StrEnum


class Color(StrEnum):
    RED = "red"


def pick(names: list[str]) -> list[str]:
    return names


class Base:
    def __init__(self, names: list[str]) -> None:
        self.names = names
        self.seen: dict[str, bool] = {}
        self.last = None if not names else names[0]

    def mark(self, name: str) -> "Base":
        self.seen[name] = True
        return self


class Child(Base):
    def all(self) -> list[str]:
        return [*self.names, *self.seen]


shared: list[str] = []
child = Child(pick(shared))
shared.append(Color.RED)
child.mark(Color.RED).mark("m")
print(child.names, child.seen, child.all(), child.last)
print([n.upper() for n in child.names], [n for n in child.names if n == "red"])
print(list(zip(child.names, [1])), list(enumerate(child.names)))
print({n: len(n) for n in child.names}, {n for n in child.names})
stack = [child.names]
while stack:
    top = stack.pop()
    print(top)
pick(shared).append("z")
print(shared, child.names is shared)
del shared[0]
print(child.names, tuple(shared), frozenset(shared))
words: list[str] = ["a", "b"]
words.append(Color.RED)
print(words, sorted(words, key=len), sorted(words, reverse=True))
words.sort()
words.extend(shared)
words.remove("red")
print(words, words.count("a"))
