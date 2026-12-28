from collections.abc import Callable
from dataclasses import dataclass
from enum import IntEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 2


def kind(value: int) -> str:
    return "level" if isinstance(value, Level) else "number"


def plain(value: int) -> str:
    return str(value)


def same(value: int) -> int:
    return value


def twice(value: int) -> int:
    return value * 2


def apply(f: Callable[[int], str], value: int) -> str:
    return f(value)


def answered(f: Callable[[int], int], value: int) -> str:
    return kind(f(value))


@dataclass
class Rule:
    check: Callable[[int], str]


class Bus:
    def __init__(self) -> None:
        self.handlers: list[Callable[[int], str]] = []

    def on(self, handler: Callable[[int], str]) -> None:
        self.handlers.append(handler)

    def send(self, value: int) -> list[str]:
        answers: list[str] = []
        for handler in self.handlers:
            answers.append(handler(value))
        return answers


def main() -> None:
    xs = [Level.LOW, 2]
    print(list(map(kind, xs)), list(map(plain, xs)), [kind(x) for x in xs])
    print(
        list(filter(lambda v: isinstance(v, Level), xs)), sorted(xs, key=lambda v: -v)
    )
    print(apply(kind, Level.HIGH), apply(kind, 3), apply(plain, Level.HIGH))
    print(answered(same, Level.LOW), answered(twice, Level.LOW))
    rule = Rule(kind)
    other = Rule(plain)
    print(rule.check(Level.LOW), other.check(2))
    bus = Bus()
    bus.on(kind)
    bus.on(plain)
    bus.on(lambda v: type(v).__name__)
    print(bus.send(Level.HIGH), bus.send(5))
    table: dict[str, Callable[[int], str]] = {"kind": kind, "plain": plain}
    for f in table.values():
        print(f(7), f(Level.LOW))


main()
