"""Unions of string literals where a value goes to other types: `object`, tuples, JSON."""

import asyncio
import json
from dataclasses import dataclass
from typing import Any, ClassVar, Final, Literal, NamedTuple, Optional, Protocol, TypedDict, TypeVar

Mode = Literal["fast", "slow"]
Level = Literal["debug", "info", "error"]
T = TypeVar("T")
DEFAULT: Final[Mode] = "slow"


class Plain:
    def __init__(self, mode: Mode, spare: Optional[Mode] = None) -> None:
        self.mode = mode
        self.spare = spare
        self.state = "idle"

    def set(self, mode: Mode) -> None:
        self.mode = mode
        self.spare = None

    def __repr__(self) -> str:
        return f"Plain({self.mode!r}, {self.spare!r}, {self.state})"


@dataclass
class Base:
    level: Level = "info"
    shown: ClassVar[Mode] = "fast"


@dataclass
class Sub(Base):
    mode: Optional[Mode] = None
    n: int = 0


class Entry(TypedDict):
    mode: Mode
    n: int


class Pair(NamedTuple):
    mode: Mode
    n: int


class Told(NamedTuple):
    mode: Mode


class HasMode(Protocol):
    mode: Mode


class Leaky:
    def __init__(self, mode: Mode) -> None:
        self.mode = mode


def of(it: HasMode) -> Mode:
    return it.mode


def leak(it: Leaky, text: Any) -> None:
    it.mode = text


def rank(level: Level) -> int:
    if level == "debug":
        return 0
    elif level == "info":
        return 1
    return 2


def anything(value: object) -> str:
    if isinstance(value, str):
        return value.title()
    return str(value)


def same(value: T) -> T:
    return value


def twice(value: T) -> list[T]:
    return [value, value]


def told(value: T) -> str:
    return f"{value} {value!r} {isinstance(value, str)} {isinstance(value, int)} {value == value}"


async def fetch(mode: Mode) -> Mode:
    await asyncio.sleep(0)
    return "slow" if mode == "fast" else "fast"


def parse(raw: str) -> Entry:
    data: Entry = json.loads(raw)
    return data


def either(mode: Mode | int) -> str:
    if isinstance(mode, int):
        return f"int {mode}"
    return f"mode {mode}"


def main() -> None:
    plain = Plain("fast", "slow")
    print(plain, plain.mode == plain.spare)
    plain.set("slow")
    print(plain, plain.spare is None, plain.mode or "none")
    sub = Sub("error", "fast", 3)
    print(sub)
    print(Sub(), Sub().mode is None, Base.shown, rank(sub.level), sub == Sub("error", "fast", 3))
    entry: Entry = {"mode": "fast", "n": 1}
    entry["mode"] = "slow"
    print(entry, json.dumps(entry), entry["mode"] == "slow")
    pair = Pair("fast", 2)
    mode, n = pair
    print(pair, mode, n, pair.mode, pair == ("fast", 2))
    print(of(plain), anything(plain.mode), anything(DEFAULT), either("fast"), either(4))
    print(parse('{"mode": "odd", "n": 2}')["mode"])
    leaky = Leaky("fast")
    leak(leaky, "other")
    print(leaky.mode)

    levels: list[Level] = ["info", "error", "debug"]
    print(sorted(levels), sorted(levels, key=rank), {level: rank(level) for level in levels})
    seen: set[Mode] = {plain.mode}
    seen.add("fast")
    print(sorted(seen), plain.mode in seen, "s" in plain.mode)
    print(plain.mode[0], plain.mode[::-1], [c for c in plain.mode], plain.mode.startswith("sl"), plain.mode * 2)
    print(f"{plain.mode:>8}|{plain.mode!r:<8}|", "%s" % plain.mode, "{}".format(plain.mode), hash(plain.mode) == hash("slow"))
    if (now := plain.mode) != "fast":
        print(now, type(now).__name__, now < "z", min(now, "a"))
    print(json.dumps(plain.mode), json.dumps(plain.spare), json.dumps([plain.mode]), json.dumps(sub.mode))
    print(same(plain.mode), same(sub.mode), twice(sub.level), told(sub.level), told(sub.mode), told(DEFAULT))
    print({Told("slow"): 1}[Told("slow")], {(sub.level, 1): 2}[("error", 1)], (sub.level, sub.mode))
    held: Any = plain.mode
    whole: Any = Told("slow")
    print(whole, whole == Told("slow"))
    print(held, held == "slow", {"k": plain.mode, "s": plain.spare})
    try:
        raise ValueError(plain.mode)
    except ValueError as error:
        print(error, error.args)


main()
print(asyncio.run(fetch("fast")))
