from typing import Callable, TypeVarTuple, Generic, Unpack

Us = TypeVarTuple("Us")
type Tagged[*Ts] = tuple[str, *Ts]


class Row[*Ts]:
    def __init__(self, *cells: *Ts) -> None:
        self.cells: tuple[*Ts] = cells

    def pre[Z](self, z: Z) -> tuple[Z, *Ts]:
        return (z, *self.cells)


class Task(Generic[Unpack[Us]]):
    def __init__(
        self, target: Callable[[Unpack[Us]], None], args: tuple[Unpack[Us]]
    ) -> None:
        self.target = target
        self.args = args

    def run(self) -> None:
        self.target(*self.args)


def label() -> str:
    return "kinds"


def tagged[*Ts](*a: *Ts) -> Tagged[*Ts]:
    return (label(), *a)


def mk[*Ts](*a: *Ts) -> Row[*Ts]:
    return Row(*a)
