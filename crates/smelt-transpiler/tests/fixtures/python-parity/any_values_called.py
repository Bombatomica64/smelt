from typing import Any


class Doubler:
    def __init__(self) -> None:
        self.calls = 0

    def __call__(self, value: int) -> int:
        self.calls += 1
        return value * 2


class Box:
    def __init__(self, action: Any) -> None:
        self.action = action
        self.best: int | None = 3

    def run(self, value: Any) -> Any:
        return self.action(value)


def first_with_runs(names: list[str], runs_of) -> str:
    for name in names:
        runs = runs_of(name)
        if runs:
            return f"{name}: {', '.join(sorted(set(runs)))}"
    return "none"


def letters(name: str) -> list[str]:
    return list(name) if len(name) > 1 else []


def call(function: Any, *values: int) -> str:
    try:
        if len(values) == 0:
            return f"gave {function()!r}"
        if len(values) == 1:
            return f"gave {function(values[0])!r}"
        return f"gave {function(values[0], values[1])!r}"
    except TypeError as error:
        text = str(error)
        return text if "callable" in text else "wrong arguments"
    except ValueError as error:
        return f"ValueError {error}"


def picky(value: int) -> int:
    if value < 0:
        raise ValueError("negative")
    return value + 1


def push(items: list[Any]) -> None:
    items.append("pushed")


def noisy(text: str) -> str:
    print("evaluated", text)
    return text


def described(box: Box, action: Any) -> None:
    if box.best is not None:
        print(box.best + 1)
        action(box)
        print("none" if box.best is None else "some")


def forget(box: Box) -> None:
    box.best = None


print(first_with_runs(["a", "bab"], letters), first_with_runs([], letters))
print(first_with_runs(["x", "yy"], lambda name: [name] * (len(name) - 1)))
print(call(picky, 4), call(picky, -4), call(picky), call(picky, 1, 2))
print(call(7, 1), call("text"), call(None, 1), call([1], 1))
doubler = Doubler()
print(call(doubler, 21), doubler.calls)
print(call(lambda left, right: left - right, 5, 3))
numbers = [1, 2]
pusher: Any = push
pusher(numbers)
print(numbers, len(numbers))
print(Box(picky).run(9), Box(letters).run("abc"))
table: dict[str, Any] = {"picky": picky, "double": doubler}
print(table["picky"](1), table["double"](2))
join: Any = lambda left, right: left + right
print(join(noisy("one"), noisy("two")))
described(Box(None), forget)
