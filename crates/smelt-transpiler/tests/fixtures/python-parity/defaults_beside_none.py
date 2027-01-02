from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Any


def wait(name: str, timeout: float | None = 30.0) -> str:
    return f"{name} {timeout}"


def take(items: list[int], limit=2) -> list[int]:
    return items[:limit]


def show(value: Any = "nothing", *, sep: str | int | None = ", ") -> str:
    return f"{value!r}{sep}{value!r}"


def pick[T](
    value: T | None, other: T | None = None, size: int | None = 3
) -> tuple[T | None, int | None]:
    return (value if value is not None else other, size)


def noted(names: list[str] | None = ["a"]) -> list[str] | None:
    if names is not None:
        names.append("b")
    return names


class Client:
    def __init__(self, url: str, retries: int | None = 5) -> None:
        self.url = url
        self.retries = retries

    def call(self, path: str, retries: int | None = -1) -> str:
        left = self.retries if retries == -1 else retries
        return f"{self.url}{path} {left}"


@dataclass
class Options:
    size: int | None = 4
    name: str | None = None
    note: Any = 1.5
    parts: list[int] | None = field(default_factory=list)


class Small(Client):
    def __init__(self, retries: int | None = 1) -> None:
        super().__init__("small:", retries)


def apply(work: Callable[[str, float | None], str]) -> str:
    return work("applied", None)


print(
    wait("a"), wait("b", None), wait("c", 1.5), wait("d", timeout=None), wait(name="e")
)
print(
    take([1, 2, 3]), take([1, 2, 3], 1), take([1, 2, 3], None), take([1, 2, 3], limit=3)
)
print(show(), show(None), show(1, sep=None), show(sep=3))
print(pick(1), pick(None, "x"), pick(None, 2, None), pick(2.5, size=None))
print(noted(), noted(None), noted(), noted(["z"]))
client = Client("http:")
print(
    client.call("/a"),
    client.call("/b", None),
    client.call("/c", 2),
    Client("x", None).call("/d"),
)
print(Options(), Options(None, "n", None, None), Options(size=None))
print(Small().call("/e"), Small(None).call("/f"))
print(apply(wait))
given: list[float | None] = [2.0, None]
print([wait("g", each) for each in given])
options: dict[str, float | None] = {"timeout": None}
print(wait("h", **options))
rest = ("i", None)
print(wait(*rest))


class Node:
    def __init__(self, name: str, size: int | None = 1, note: Any = "n") -> None:
        self.name = name
        self.size = size
        self.note = note

    def __repr__(self) -> str:
        return f"Node({self.name!r}, {self.size!r}, {self.note!r})"


fields: dict[str, Any] = {"name": "a", "size": None}
print(Node(**fields), Node("b", **{"note": None}), Node(**{"name": "c"}))


def one(value: Any = "nothing") -> str:
    return f"{value!r}"


def two(value: int | str | None = 7) -> str:
    return f"{value!r}"


def maybe(n: int) -> int | None:
    return n if n > 0 else None


def anything(n: int) -> Any:
    return n if n > 0 else None


def nothing() -> None:
    print("asked")


print(one(maybe(1)), one(maybe(0)), one(anything(0)), one(nothing()), one([maybe(0)]))
print(two(maybe(1)), two(maybe(0)), two(anything(0)), two(nothing()), two("a"), two())
