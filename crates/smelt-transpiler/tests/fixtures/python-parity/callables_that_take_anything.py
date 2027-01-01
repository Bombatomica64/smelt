"""`Callable[..., R]`: called with anything, and answers an `R`."""

from collections.abc import Callable
from typing import Any


def add(a: int, b: int = 1) -> int:
    return a + b


def shout(word: str, *, times: int = 1) -> str:
    return word.upper() * times


def total(f: Callable[..., int], xs: list[int]) -> int:
    return f(*xs) + f(1) * 2


def twice(f: Callable[..., str]) -> str:
    text = f("a", times=2)
    return text.lower() + text[0]


class Bus:
    def __init__(self) -> None:
        self.handlers: dict[str, list[Callable[..., None]]] = {}

    def on(self, name: str, handler: Callable[..., None]) -> None:
        self.handlers.setdefault(name, []).append(handler)

    def emit(self, name: str, *args: Any, **named: Any) -> None:
        for handler in self.handlers.get(name, []):
            handler(*args, **named)


def log(message: str, level: int = 0) -> None:
    print("log", level, message)


def show(*parts: str, level: int = 9) -> None:
    print("show", parts, level)


def run(f: Callable) -> Any:
    return f()


print(total(add, [3, 4]))
print(twice(shout))
bus = Bus()
bus.on("x", log)
bus.on("x", show)
bus.emit("x", "hello", level=3)
bus.emit("x", "again")
print(run(lambda: 5))
maybe: Callable[..., int] | None = None
print(maybe is None)
maybe = add
print(maybe(4), maybe(4, b=6))
