import asyncio
from typing import Any, Awaitable, Callable, Generic, TypeVar

F = TypeVar("F", bound=Callable[..., Any])


class Registry:
    def __init__(self) -> None:
        self.names: list[str] = []
        self.table: dict[str, Callable[[int], int]] = {}

    def register(self, f: Callable[[int], int]) -> Callable[[int], int]:
        self.table[str(len(self.table))] = f
        return f

    def named(
        self, name: str
    ) -> Callable[[Callable[[int], int]], Callable[[int], int]]:
        def deco(f: Callable[[int], int]) -> Callable[[int], int]:
            self.names.append(name)
            self.table[name] = f
            return f

        return deco

    def mark(self, f: F) -> F:
        self.names.append("mark")
        return f


reg = Registry()


@reg.register
def one(n: int) -> int:
    return n + 1


@reg.named("deux")
def two(n: int) -> int:
    return n + 2


@reg.mark
def three(a: int, b: str = "x") -> str:
    return b * a


def use() -> str:
    return three(3) + str(two(1))


print(one(1), two(1), three(2, b="z"), use(), reg.names)
print([(k, f(10)) for k, f in reg.table.items()])


class Event[T]:
    def __init__(self, name: str) -> None:
        self.name = name
        self.handlers: list[Callable[[T], None]] = []

    def on(self, f: Callable[[T], None]) -> Callable[[T], None]:
        self.handlers.append(f)
        return f

    def fire(self, x: T) -> None:
        for h in self.handlers:
            h(x)


saved: Event[str] = Event("saved")


@saved.on
def log(text: str) -> None:
    print("log", text)


@saved.on
def size(text: str) -> None:
    print("size", len(text))


saved.fire("abc")
log("direct")


class Hook:
    def __init__(self, f: Callable[[int], int]) -> None:
        self.f = f
        self.n = 0

    def __call__(self, x: int) -> int:
        self.n += 1
        return self.f(x)


class App:
    def __init__(self) -> None:
        self.routes: dict[str, Callable[[str], Awaitable[str]]] = {}

    def get(
        self, path: str
    ) -> Callable[[Callable[[str], Awaitable[str]]], Callable[[str], Awaitable[str]]]:
        def deco(f: Callable[[str], Awaitable[str]]) -> Callable[[str], Awaitable[str]]:
            self.routes[path] = f
            return f

        return deco

    async def handle(self, path: str) -> str:
        return await self.routes[path](path)


app = App()


@app.get("/a")
async def route_a(p: str) -> str:
    await asyncio.sleep(0)
    return "A" + p


@app.get("/b")
async def route_b(p: str) -> str:
    return "B" + p


def outer(k: int) -> tuple[int, int]:
    @Hook
    def add(x: int) -> int:
        return x + k

    local = App()

    @local.get("/n")
    async def inner(p: str) -> str:
        return p * k

    print(list(local.routes))
    return (add(1) + add(2), add.n)


print(outer(3))
print(
    asyncio.run(app.handle("/a")),
    asyncio.run(app.handle("/b")),
    asyncio.run(route_a("!")),
    list(app.routes),
)

R = TypeVar("R")
T = TypeVar("T")


class Bus(Generic[T]):
    def __init__(self, n: T) -> None:
        self.n = n

    def tagged(
        self, tag: T
    ) -> Callable[[Callable[[T], R]], Callable[[T], tuple[T, R]]]:
        def deco(f: Callable[[T], R]) -> Callable[[T], tuple[T, R]]:
            def run(x: T) -> tuple[T, R]:
                return (tag, f(x))

            return run

        return deco


nums = Bus(4)


@nums.tagged(7)
def half(n: int) -> float:
    return n / 2


print(half(5))


def show(n: int) -> str:
    return str(n)


print(nums.tagged(1)(show)(3))


def tagged(tag: T) -> Callable[[Callable[[T], R]], Callable[[T], tuple[T, R]]]:
    def deco(f: Callable[[T], R]) -> Callable[[T], tuple[T, R]]:
        def run(x: T) -> tuple[T, R]:
            return (tag, f(x))

        return run

    return deco


@tagged(7)
def half_tn1(n: int) -> float:
    return n / 2


print(half_tn1(5))


class Bus_tm2(Generic[T]):
    def __init__(self) -> None:
        self.n = 1

    def tagged(
        self, tag: T
    ) -> Callable[[Callable[[T], T]], Callable[[T], tuple[T, T]]]:
        def deco(f: Callable[[T], T]) -> Callable[[T], tuple[T, T]]:
            def run(x: T) -> tuple[T, T]:
                return (tag, f(x))

            return run

        return deco


class Loud(Bus_tm2[str]):
    pass


def up(s: str) -> str:
    return s.upper()


print(Loud().tagged("a")(up)("b"))


class Registry_tf1:
    def __init__(self) -> None:
        self.names: list[str] = []

    def register(self, f: Callable[[int], int]) -> Callable[[int], int]:
        self.names.append("r")
        return f


reg_tf1 = Registry_tf1()


def u_one(n: int) -> int:
    return n + 1


def u_two(n: int) -> int:
    return n + 2


d_one: Callable[[int], int] = reg_tf1.register(u_one)


def one_tf1(n: int) -> int:
    return d_one(n)


two_tf1 = reg_tf1.register(u_two)
print(one_tf1(1), two_tf1(2), reg_tf1.names)


class Registry_tf2:
    def __init__(self) -> None:
        self.names: list[str] = []

    def named(
        self, name: str
    ) -> Callable[[Callable[[int], int]], Callable[[int], int]]:
        def deco(f: Callable[[int], int]) -> Callable[[int], int]:
            self.names.append(name)
            return f

        return deco


reg_tf2 = Registry_tf2()


def u_one_tf2(n: int) -> int:
    return n + 1


d_one_tf2: Callable[[int], int] = reg_tf2.named("a")(u_one_tf2)


def one_tf2(n: int) -> int:
    return d_one_tf2(n)


print(one_tf2(1), reg_tf2.names)
