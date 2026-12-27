from typing import Callable, Generic, TypeVar


class Bus[T]:
    def __init__(self, t: T) -> None:
        self.t = t

    def tagged[R](
        self, tag: T
    ) -> Callable[[Callable[[T], R]], Callable[[T], tuple[T, R]]]:
        def deco(f: Callable[[T], R]) -> Callable[[T], tuple[T, R]]:
            def run(x: T) -> tuple[T, R]:
                return (tag, f(x))

            return run

        return deco


def half(n: int) -> float:
    return n / 2


nums = Bus(1)
print(nums.tagged(7)(half)(5))


class Bus_tk2:
    def tagged[R](
        self, tag: int
    ) -> Callable[[Callable[[int], R]], Callable[[int], tuple[int, R]]]:
        def deco(f: Callable[[int], R]) -> Callable[[int], tuple[int, R]]:
            def run(x: int) -> tuple[int, R]:
                return (tag, f(x))

            return run

        return deco


def half_tk2(n: int) -> float:
    return n / 2


nums_tk2 = Bus_tk2()
print(nums_tk2.tagged(7)(half_tk2)(5))
print(nums_tk2.tagged(7)(lambda n: str(n))(5))


def tagged[T, R](tag: T) -> Callable[[Callable[[T], R]], Callable[[T], tuple[T, R]]]:
    def deco(f: Callable[[T], R]) -> Callable[[T], tuple[T, R]]:
        def run(x: T) -> tuple[T, R]:
            return (tag, f(x))

        return run

    return deco


def half_tk3(n: int) -> float:
    return n / 2


print(tagged(7)(half_tk3)(5))

T = TypeVar("T")
R = TypeVar("R")


class Bus_tk4(Generic[T]):
    def __init__(self, t: T) -> None:
        self.t = t

    def tagged(
        self, tag: T
    ) -> Callable[[Callable[[T], R]], Callable[[T], tuple[T, R]]]:
        def deco(f: Callable[[T], R]) -> Callable[[T], tuple[T, R]]:
            def run(x: T) -> tuple[T, R]:
                return (tag, f(x))

            return run

        return deco


def half_tk4(n: int) -> float:
    return n / 2


nums_tk4 = Bus_tk4(1)
print(nums_tk4.tagged(7)(half_tk4)(5))


def tagged_tk5[T, R](
    tag: T,
) -> Callable[[Callable[[T], R]], Callable[[T], tuple[T, R]]]:
    def deco(f: Callable[[T], R]) -> Callable[[T], tuple[T, R]]:
        def run(x: T) -> tuple[T, R]:
            return (tag, f(x))

        return run

    return deco


def half_tk5(n: int) -> float:
    return n / 2


print(tagged_tk5(7)(half_tk5)(5), tagged_tk5(7)(lambda n: str(n))(5))


class Bus_tk7[T]:
    def __init__(self, t: T) -> None:
        self.t = t

    def keep(self, tag: T) -> Callable[[T], tuple[T, T]]:
        def run(x: T) -> tuple[T, T]:
            return (tag, x)

        return run


class Loud(Bus_tk7[str]):
    pass


print(Loud("a").keep("b")("c"))


def twice(f: Callable[[int], int]) -> Callable[[int], int]:
    def g(n: int) -> int:
        return f(f(n))

    return g


class Named[**P, R]:
    def __init__(self, f: Callable[P, R]) -> None:
        self.f = f

    def __call__(self, *args: P.args, **kwargs: P.kwargs) -> R:
        return self.f(*args, **kwargs)


def u(n: int) -> int:
    return n + 1


inc = Named(twice(u))
print(inc(1))


class Bus_tm1(Generic[T]):
    def __init__(self) -> None:
        self.n = 1

    def tagged(self, tag: T) -> Callable[[T], tuple[T, T]]:
        def run(x: T) -> tuple[T, T]:
            return (tag, x)

        return run


class Loud_tm1(Bus_tm1[str]):
    pass


print(Loud_tm1().tagged("a")("b"))
b: Bus_tm1[int] = Bus_tm1()
print(b.tagged(1)(2))


class Bus_tm3(Generic[T]):
    def __init__(self) -> None:
        self.n = 1

    def tagged(self, tag: T, f: Callable[[T], R]) -> Callable[[T], tuple[T, R]]:
        def run(x: T) -> tuple[T, R]:
            return (tag, f(x))

        return run


class Loud_tm3(Bus_tm3[str]):
    pass


def up(s: str) -> int:
    return len(s)


print(Loud_tm3().tagged("a", up)("b"))


class Bus_tm4(Generic[T]):
    def __init__(self) -> None:
        self.n = 1

    def twice(self, tag: T, f: Callable[[T], R]) -> list[tuple[T, R]]:
        return [(tag, f(tag)) for _ in range(2)]


class Loud_tm4(Bus_tm4[str]):
    pass


def up_tm4(s: str) -> int:
    return len(s)


print(Loud_tm4().twice("a", up_tm4))
b_tm4: Bus_tm4[int] = Bus_tm4()
print(b_tm4.twice(1, str))
