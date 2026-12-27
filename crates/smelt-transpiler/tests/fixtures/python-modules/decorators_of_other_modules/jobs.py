import kinds
import lib
from lib import reg as registry


@registry.add
def one(n: int) -> int:
    return n + 1


@lib.reg.add
def two(n: int) -> int:
    return n + 2


@kinds.Counted
def join(a: str, b: str = "-") -> str:
    return a + b


@lib.boxed
def neg(n: int) -> int:
    return -n
