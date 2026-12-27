"""`isinstance` of an exception whose static type is above the class asked for.

Every exception but one of the program's own classes has one type; which class
it is of is known only when it runs.
"""

from typing import Any


class ShopError(Exception):
    pass


class RefusedError(ShopError):
    def __init__(self, code: int) -> None:
        super().__init__(f"refused {code}")
        self.code = code


class PlainError(ValueError):
    pass


def raised(kind: int) -> None:
    if kind == 0:
        raise RefusedError(4)
    if kind == 1:
        raise ShopError("shop")
    if kind == 2:
        raise PlainError("plain")
    if kind == 3:
        raise KeyError("k")
    if kind == 4:
        raise IndexError("i")
    if kind == 5:
        raise ZeroDivisionError("z")
    raise ValueError("v")


def described(error: Exception) -> str:
    if isinstance(error, RefusedError):
        return f"code {error.code}"
    if isinstance(error, (PlainError, ZeroDivisionError)):
        return "plain or zero"
    if isinstance(error, LookupError):
        return "lookup " + type(error).__name__
    return "other"


def matched(error: BaseException) -> str:
    match error:
        case RefusedError(code=code):
            return f"code {code}"
        case ShopError():
            return "shop"
        case KeyError() | IndexError():
            return "missing"
        case _:
            return "other"


def held(value: Any) -> str:
    if isinstance(value, RefusedError):
        return f"any {value.code}"
    return f"any {isinstance(value, ShopError)} {isinstance(value, ValueError)} {isinstance(value, Exception)}"


def one_of(value: ShopError | int) -> int:
    return value.code if isinstance(value, RefusedError) else 0


def either(value: ShopError | KeyError | int) -> str:
    if isinstance(value, RefusedError):
        return "either refused"
    if isinstance(value, ShopError):
        return "either shop"
    if isinstance(value, int):
        return f"either {value + 1}"
    return f"either {isinstance(value, LookupError)}"


for kind in range(7):
    try:
        raised(kind)
    except Exception as error:
        print(
            kind,
            isinstance(error, RefusedError),
            isinstance(error, ShopError),
            isinstance(error, ValueError),
        )
        print(described(error), matched(error), held(error))
        print(
            not isinstance(error, KeyError),
            isinstance(error, Exception),
            isinstance(error, OSError),
        )
try:
    raised(2)
except ValueError as error:
    print(isinstance(error, PlainError), isinstance(error, UnicodeDecodeError))
try:
    raised(3)
except (LookupError, ShopError) as error:
    print(
        isinstance(error, KeyError),
        isinstance(error, IndexError),
        isinstance(error, RefusedError),
    )
print(either(RefusedError(7)), either(ShopError("s")), either(KeyError("k")), either(4))
saved: list[Exception] = [RefusedError(1), ValueError("x"), ShopError("s")]
print(
    [isinstance(one, RefusedError) for one in saved],
    [one.code for one in saved if isinstance(one, RefusedError)],
)
print(one_of(RefusedError(8)), one_of(ShopError("s")), one_of(1))
