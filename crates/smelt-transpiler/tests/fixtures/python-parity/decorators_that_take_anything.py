"""Decorators typed by `Callable[..., R]`, over functions and methods."""

from collections.abc import Callable
from functools import wraps
from typing import Any

calls: list[str] = []


def logged(f: Callable[..., Any]) -> Callable[..., Any]:
    def inner(*args: Any, **kw: Any) -> Any:
        print("call", args, kw)
        return f(*args, **kw)

    return inner


def named(f: Callable[..., int]) -> Callable[..., int]:
    @wraps(f)
    def wrapper(*args: Any, **kw: Any) -> int:
        calls.append(f"{len(args)} {sorted(kw)}")
        return f(*args, **kw) + 1

    return wrapper


def retry(times: int) -> Callable[[Callable[..., Any]], Callable[..., Any]]:
    def decorate(f: Callable[..., Any]) -> Callable[..., Any]:
        def inner(*args: Any, **kw: Any) -> Any:
            for left in range(times, 0, -1):
                try:
                    return f(*args, **kw)
                except ValueError as error:
                    print("failed", error, left)
            return None

        return inner

    return decorate


@logged
def add(a: int, b: int = 1) -> int:
    return a + b


@named
def mul(a: int, b: int = 2) -> int:
    return a * b


@retry(2)
def risky(n: int, limit: int = 3) -> str:
    if n > limit:
        raise ValueError(n)
    return "fine"


class Service:
    def __init__(self, k: int) -> None:
        self.k = k

    @logged
    def scale(self, n: int, by: int = 2) -> int:
        return self.k * n * by

    def __repr__(self) -> str:
        return f"Service({self.k})"


print(add(1), add(1, b=4))
print(mul(3), mul(a=3, b=3) + 1, calls)
print(risky(1), risky(9), risky(9, limit=10))
print(Service(2).scale(3), Service(2).scale(3, by=1))
try:
    add()
except TypeError as error:
    print(error)
try:
    Service(1).scale()
except TypeError as error:
    print(error)
