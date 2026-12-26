import asyncio
from functools import cache, lru_cache
from typing import Awaitable, Callable, no_type_check


class App:
    def __init__(self) -> None:
        self.n = 0

    def add(self, f: Callable[[int], int]) -> Callable[[int], int]:
        self.n += 1
        return f


def outer() -> int:
    app = App()

    @app.add
    def f(x: int) -> int:
        return x

    return app.n + f(1)


print(outer())


def outer_tg2() -> int:
    ran: list[int] = []

    @lru_cache(maxsize=None)
    def f(x: int) -> int:
        ran.append(x)
        return x

    f(1)
    f(1)
    return len(ran)


print(outer_tg2())


def outer_tg3(k: int) -> list[str]:
    ran: list[str] = []

    @lru_cache(maxsize=2)
    def f(x: int, y: str = "d") -> str:
        ran.append(f"{x}{y}")
        return y * x

    f(1)
    f(2)
    f(1)
    f(3)
    f(1)
    f(2)

    @cache
    def fib(n: int) -> int:
        ran.append(str(n))
        return n if n < 2 else fib(n - 1) + fib(n - 2)

    @lru_cache
    def once() -> float:
        ran.append("once")
        return k / 2

    ran.append(str(once() + once() + fib(6)))
    return ran


print(outer_tg3(3))
print(outer_tg3(4))


def fin(x: int) -> int:
    @no_type_check
    def g(n: int) -> int:
        return n + x

    return g(1)


print(fin(2))


def keyed(x: float) -> float:
    @cache
    def h(a: float, *, b: int = 2) -> float:
        print("h", a, b)
        return a * b

    return h(x) + h(x, b=3) + h(1.5)


print(keyed(1.5))


class App_th2:
    def __init__(self) -> None:
        self.routes: dict[str, Callable[[str], Awaitable[str]]] = {}

    def get(
        self, path: str
    ) -> Callable[[Callable[[str], Awaitable[str]]], Callable[[str], Awaitable[str]]]:
        def deco(f: Callable[[str], Awaitable[str]]) -> Callable[[str], Awaitable[str]]:
            self.routes[path] = f
            return f

        return deco


def outer_th2(k: int) -> App_th2:
    local = App_th2()

    async def inner(p: str) -> str:
        return p * k

    local.get("/n")(inner)
    return local


async def main() -> None:
    a = outer_th2(2)
    print(await a.routes["/n"]("x"))


asyncio.run(main())


def loud(f: Callable[[int], int]) -> Callable[[int], int]:
    def run(n: int) -> int:
        print("n", n)
        return f(n)

    return run


def outer_ti1(k: int) -> int:
    @loud
    def fact(n: int) -> int:
        return k if n < 1 else n * fact(n - 1)

    return fact(3)


print(outer_ti1(2))
