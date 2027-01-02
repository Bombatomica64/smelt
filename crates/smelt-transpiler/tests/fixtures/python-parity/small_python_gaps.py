# Small programs that were once refused or wrong.
from typing import Any


def size(value: dict[str, int] | str) -> str:
    return "text" if isinstance(value, str) else f"dict {len(value)}"


def outer(number: int) -> str:
    def both(value: int) -> str:
        return shown(value) + shown(value, 3) + scaled(value / 8) + scaled(1.5, scale=0.5) + joined("a")

    def shown(value: Any, name: Any = "x") -> str:
        return f"{name}={value} "

    def scaled(value: float, scale: float = 2) -> str:
        return f"{value * scale} "

    def joined(text: str, more: list[str] | None = None, end: str = made()) -> str:
        return text + str(more) + end

    return both(number)


def made() -> str:
    print("the default is made")
    return "!"


def held(step: int) -> str:
    def call() -> str:
        return given() + given("!")

    def given(text: Any = step * 10) -> str:
        return str(text)

    step += 1
    return call()


print(sorted("banana"), sorted("héllo", reverse=True), sorted(""))
print(size({}), size("a"), size({"a": 1}))
empty: dict[str, int] | str = {}
print(empty)
print(outer(4))
print(held(1), held(2))

items: list[int] = []
last = None
for item in items:
    last = item
print(last)
rows: list[dict[str, Any]] = []
found = None
for found in rows:
    print(found)
print(found)
seen = None
for seen in [1, 2]:
    pass
print(seen)
best = None
for word in ["a", "bcd", "ef"]:
    if best is None or len(word) > len(best):
        best = word
print(best)
best = 3
print(best + 1)
value = 1
print(value + 1)
value = "a"
for letter in ["b", "c"]:
    value = value + letter
print(value.upper())
value = [value, "d"]
print(value)
value = None
print(value)
for value in [1.5]:
    print(value)
value = str(value)
print(value)
either = 1
read = lambda: either
either = "changed"
print(read())
for number, value in [(1, "x"), (2, "y")]:
    print(number, value)
no_pairs: list[tuple[int, str]] = []
number = None
name = None
for number, name in no_pairs:
    print(number, name)
print(number, name)
