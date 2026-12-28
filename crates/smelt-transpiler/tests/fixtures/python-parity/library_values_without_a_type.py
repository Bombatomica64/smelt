"""Library values where nothing says what they are, and the tests on them."""

import io
from pathlib import Path
from typing import Any


def show(value: object) -> str:
    if isinstance(value, (Path, bytes)):
        return f"{type(value).__name__} {value!r}"
    if isinstance(value, io.TextIOWrapper):
        return f"file {value.name}"
    return f"other {value}"


def text_of(value: bytes | str) -> str:
    return value.decode() if isinstance(value, bytes) else value


def sizes(values: dict[bytes, list[bytes]]) -> list[int]:
    return [
        len(key) + sum(len(item) for item in items) for key, items in values.items()
    ]


things: list[Any] = [Path("a/b"), b"\x01x", "s", 3, None]
print([show(thing) for thing in things], things)
print(
    sorted([b"b", b"a", b"ab"]),
    max(b"x", b"y"),
    b"a" < b"b",
    {b"k": 1}[b"k"],
    {b"a", b"a"},
    b"" or b"empty",
)
print(text_of(b"abc"), text_of("abc"), sizes({b"ab": [b"c", b"de"], b"": []}))
print(
    b"a" + b"b",
    b"ab" == b"ab",
    b"ab" != b"a",
    hash(b"x") == hash(b"x"),
    str(b"q"),
    f"{b'q'}",
    repr(b"\n"),
)
print(type(b"x").__name__, type(Path("x")).__name__, isinstance(Path("x"), Path))
total: bytes = b""
for piece in (b"a", b"b"):
    total += piece
print(
    total,
    things[0] == Path("a/b"),
    things[0] != "a/b",
    Path("a/b") in things,
    things.index(b"\x01x"),
)
with open("/dev/null") as handle:
    print(show(handle), type(handle).__name__, bool(handle), handle == handle)
with open("/dev/null", "rb") as raw:
    print(type(raw).__name__, raw)
pair: tuple[Path, int] = (Path("p"), 1)
path, count = pair
print(path, count, pair == (Path("p"), 1), sorted([(Path("b"), 1), (Path("a"), 2)]))
print(
    "path: " + str(path),
    "%r and %s" % (path, path),
    f"{path!s:>5}|",
    ", ".join(map(str, [path, path])),
)
nested: dict[str, dict[Path, bytes]] = {"x": {path: b"1"}}
nested["x"][Path("q")] = b"2"
print(
    nested,
    nested["x"].get(Path("p")),
    nested["x"].get(Path("none")),
    nested["x"].pop(Path("q")),
    nested,
)
