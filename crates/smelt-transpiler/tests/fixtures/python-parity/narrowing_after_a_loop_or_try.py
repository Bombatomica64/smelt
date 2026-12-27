from __future__ import annotations


class Box:
    def __init__(self) -> None:
        self.items: list[int] | None = None
        self.count: int | None = None

    def reset(self) -> None:
        self.items = None

    def late(self) -> str:
        if self.items is None:
            self.items = [1]
        self.reset()
        return str(self.items)

    def bump(self) -> int:
        if self.count is None:
            self.count = 10
        self.count += 1
        self.count *= 2
        return self.count


def loop(values: list[int]) -> list[str]:
    last: int | None = None
    out: list[str] = []
    for value in values:
        if last is None:
            out.append("first")
        else:
            out.append(str(value - last))
        last = value
        if value == 3:
            last = None
    out.append(str(last))
    return out


def attempt(text: str) -> str:
    found: int | None = None
    try:
        found = int(text)
        found += 1
    except ValueError:
        return "bad " + str(found)
    return str(found + 1)


def after(flag: bool) -> str:
    text: str | None = None
    while text is None:
        if flag:
            text = "yes"
        else:
            text = "no"
            break
    return text.upper()


def nested(names: dict[str, list[int]] | None = None) -> dict[str, list[int]]:
    if names is None:
        names = {}
    names.setdefault("a", []).append(1)
    names["b"] = [2]
    names["b"] += [3]
    return names


def swap(first: str | None, second: str | None) -> str:
    if first is None or second is None:
        first, second = second or "s", first or "f"
    return first + second


def shared(items: list[int] | None = None) -> list[int]:
    if items is None:
        items = []
    items.append(len(items))
    return items


def back(value: int | None) -> int | None:
    if value is None:
        value = 3
    value = None if value > 2 else value
    return value


def closing(values: list[int] | None = None) -> list[int]:
    if values is None:
        values = [5]
    held = values
    held.append(6)
    return values


def endless(limit: int) -> str:
    found: str | None = None
    tries = 0
    while True:
        tries += 1
        if tries > limit:
            found = "at " + str(tries)
            break
    return found.upper()


def some_breaks(words: list[str]) -> str:
    seen: str | None = None
    while len(words) > 0:
        if words[0] == "stop":
            seen = "stopped"
            break
        words.pop(0)
    return "none" if seen is None else seen


def finally_clears() -> str:
    text: str | None = None
    while text is None:
        try:
            text = "set"
            break
        finally:
            text = None
    return str(text)


box = Box()
print(box.late(), box.bump(), box.bump())
print(loop([1, 2, 3, 4, 6]))
print(attempt("4"), attempt("x"), after(True), after(False))
print(nested(), nested({"a": [0]}))
print(swap(None, "q"), swap("a", None), swap("a", "b"))
mine = [7]
print(shared(), shared(mine), mine, shared())
print(back(None), back(1), closing(), closing([1]))
print(endless(3), some_breaks(["a", "stop"]), some_breaks(["a"]), finally_clears())


def handlers(text: str, value: int | None) -> str:
    try:
        number = int(text)
    except ValueError:
        if value is None:
            return "none"
        value += 1
    except TypeError:
        return "type " + str(value)
    return str(value)


def filled(text: str) -> int:
    found: int | None = None
    try:
        found = int(text)
    except ValueError:
        found = -1
    else:
        found += 100
    return found + 1


def cleaned(text: str) -> str:
    found: int | None = None
    try:
        found = int(text)
    finally:
        found = None
    return str(found)


print(handlers("1", None), handlers("x", None), handlers("x", 4), filled("5"), filled("q"), cleaned("3"))
