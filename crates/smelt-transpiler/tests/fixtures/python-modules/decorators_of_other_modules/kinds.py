from typing import Callable


class Counted[**P, R]:
    def __init__(self, f: Callable[P, R]) -> None:
        self.f = f
        self.calls = 0

    def __call__(self, *args: P.args, **kwargs: P.kwargs) -> R:
        self.calls += 1
        return self.f(*args, **kwargs)


class Registry:
    def __init__(self, name: str) -> None:
        self.name = name
        self.known: list[Callable[[int], int]] = []

    def add(self, f: Callable[[int], int]) -> Callable[[int], int]:
        self.known.append(f)
        return f
