"""Unions of string literals: variables, parameters, results and attributes."""

import json
from dataclasses import dataclass, field
from typing import Any, Callable, Literal, Optional

Mode = Literal["fast", "slow"]
Wider = Mode | Literal["off"]


@dataclass
class Car:
    mode: Mode
    n: int


@dataclass(frozen=True, order=True)
class Key:
    mode: Mode
    kind: Literal["a", "b"] = "a"


@dataclass
class Loose:
    mode: Mode


@dataclass
class Spilled:
    mode: Mode


class Truck:
    def __init__(self, mode: Mode, spare: Optional[Mode] = None) -> None:
        self.mode: Mode = mode
        self.spare = spare

    def turn(self, mode: Mode) -> Mode:
        was = self.mode
        self.mode = mode
        return was

    @classmethod
    def make(cls, mode: Mode) -> "Truck":
        return cls(mode)


class Van(Car):
    def __init__(self, mode: Mode) -> None:
        super().__init__(mode, 4)


class Box:
    def __init__(self, first: Mode, second: Mode) -> None:
        self.first = first
        self.second = second


class Odd(Box):
    def __init__(self, text: str) -> None:
        super().__init__("fast", text)  # type: ignore


current: Mode = "slow"


def swap(mode: Mode) -> Mode:
    global current
    was = current
    current = mode
    return was


def turn(mode: Mode) -> Mode:
    return "slow" if mode == "fast" else "fast"


def widen(mode: Mode) -> Wider:
    return mode if mode != "slow" else "off"


def maybe(n: int) -> Optional[Mode]:
    return "fast" if n > 1 else None


def pick(mode: Mode = "slow", other: Mode | None = None) -> str:
    return f"{mode}/{other}/{mode.upper()}/{len(mode)}/{mode!r}"


def held(mode: Mode) -> Mode:
    return mode


def checked(word: str) -> Mode:
    if word == "fast" or word == "slow":
        return word
    return "slow"


def listed(word: str) -> Mode:
    if word in ("fast", "slow"):
        return word
    return "slow"


def speed(mode: Mode) -> int:
    match mode:
        case "fast":
            return 2
        case "slow":
            return 1


def loose(word: str) -> Loose:
    return Loose(word)  # type: ignore


def spill(target: Spilled, value: Any) -> None:
    target.mode = value


def shown(value: object) -> str:
    return f"{value} {value!r}"


def main() -> None:
    car = Car("fast", 1)
    car.mode = turn(car.mode)
    print(car, car.mode, repr(car.mode), car == Car("slow", 1), car.mode in ("fast", "x"))
    print(turn("fast"), widen("slow"), widen("fast"), maybe(1), maybe(2), pick(), pick("fast", "slow"))
    print(checked("fast"), checked("zzz"), listed("fast"), listed("no"), speed("fast"), speed("slow"))
    keys = {Key("slow"): 1, Key("fast", "b"): 2}
    print(keys, keys[Key("slow")], hash(Key("slow")) == hash(Key("slow")))
    truck = Truck.make("fast")
    print(truck.turn("slow"), truck.mode, truck.spare, Truck("slow", "fast").spare)
    print(Van("slow"), Van("fast").mode == "fast", Odd("other").second, Odd("slow").first, Box("slow", "fast").second)
    print(swap("fast"), current, swap("slow"), current)
    print(loose("other"), loose("fast").mode)
    spilled = Spilled("fast")
    spill(spilled, "wrong")
    print(spilled, shown(car.mode), shown(maybe(1)))
    f: Callable[[Mode], Mode] = held
    print(f("fast"), [turn(mode) for mode in ("fast", "slow")])
    print(json.dumps({"mode": car.mode, "all": [car.mode, maybe(1)]}), car.mode + "!", "sl" + car.mode[2:], car.mode < "z")
    table: dict[Mode, int] = {"fast": 1}
    table[car.mode] = 2
    print(table, table[turn("slow")], isinstance(car.mode, str), bool(car.mode), max(car.mode, "fast"))
    counts: dict[str, list[Mode]] = {}
    counts.setdefault(car.mode, []).append(car.mode)
    print(counts, "-".join([car.mode, turn(car.mode)]), "%s|%5s" % (car.mode, "x"), f"{car.mode:>6}|")


main()
