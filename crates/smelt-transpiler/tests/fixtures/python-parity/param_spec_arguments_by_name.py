from collections.abc import Callable


class Task[**P, R]:
    """Runs a function later, and counts the runs."""

    def __init__(self, f: Callable[P, R]) -> None:
        self.f = f
        self.count = 0

    def run(self, *args: P.args, **kwargs: P.kwargs) -> R:
        self.count += 1
        return self.f(*args, **kwargs)

    def __call__(self, *args: P.args, **kwargs: P.kwargs) -> R:
        return self.f(*args, **kwargs)

    def twice(self, note: str, *args: P.args, **kwargs: P.kwargs) -> list[R]:
        print("  twice", note)
        return [self.f(*args, **kwargs), self.f(*args, **kwargs)]


class Keyed[R, **P]:
    def __init__(self, f: Callable[P, R]) -> None:
        self.f = f

    def ask(self, *args: P.args, **kwargs: P.kwargs) -> R:
        return self.f(*args, **kwargs)


class Owner:
    def __init__(self) -> None:
        self.task = Task(area)


def area(width: int, height: int = 10, unit: str = "m") -> str:
    return f"{width * height} {unit}"


def said[T](name: str, value: T) -> T:
    print("  ", name)
    return value


def in_a_local() -> None:
    task = Task(area)
    print(task.run(width=2, height=3), task.run(4, unit="cm"), task(5, height=6))
    print(task(height=said("height", 7), width=said("width", 8)), task.count)
    print(task.twice("n", unit="km", width=2))


def of_a_parameter(owner: Owner) -> None:
    print(owner.task.run(height=2, width=9), owner.task(1, unit="u"))


made = Task(area)
print(made.run(height=2, width=3), made(1, unit="in"), made.count)
in_a_local()
of_a_parameter(Owner())
print(Task(area).run(width=3), [Task(area)][0].run(unit="q", width=1))
print(Keyed(area).ask(unit="k", width=3))
print(
    made.twice(
        said("note", "z"), said("w", 1), unit=said("unit", "u"), height=said("h", 5)
    )
)
