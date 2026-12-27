from typing import Callable
from kinds import Registry, Counted


reg = Registry("lib")


def boxed(f: Callable[[int], int]) -> Counted[[int], int]:
    return Counted(f)
