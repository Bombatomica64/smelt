from enum import IntEnum, StrEnum


class Machine:
    class State(IntEnum):
        IDLE = 1
        BUSY = 2

    def __init__(self, state: int) -> None:
        self.state = state

    def busy(self) -> bool:
        return (
            isinstance(self.state, Machine.State) and self.state is Machine.State.BUSY
        )


class Color(StrEnum):
    RED = "red"


PAINTED: list[list[str]] = []


def paint(names: list[str]) -> None:
    names.append(Color.RED)
    PAINTED.append(names)


def told(value: int) -> str:
    if isinstance(value, Machine.State):
        return f"state {value.name}"
    return f"number {value}"


class Lamp:
    class State(StrEnum):
        ON = "on"
        OFF = "off"

    name: str = "lamp"

    def __init__(self, state: str) -> None:
        self.state = state
        self.first = Lamp.State.OFF

    def lit(self) -> bool:
        return isinstance(self.state, Lamp.State)


def lamp(value: str) -> str:
    return "lamp" if isinstance(value, Lamp.State) else "text"
