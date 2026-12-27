from collections.abc import Callable
from typing import Protocol, TypeVar, Union

type Pair[T] = tuple[T, T]
Num = Union[int, float]
type Pred[T] = Callable[[T], bool]
T = TypeVar("T")
Named = dict[str, T]


class Op(Protocol):
    def __call__(self, a: int, b: int = 2) -> int: ...
