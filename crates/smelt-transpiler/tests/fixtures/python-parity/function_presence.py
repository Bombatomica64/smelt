from collections.abc import Callable

Step = Callable[[int], int]


def double(n: int) -> int:
    return n * 2


def checked(n: int) -> int:
    if n < 0:
        raise ValueError("negative")
    return n


def pick(flag: bool) -> Step | None:
    return checked if flag else None


def shown(label: str, show: Callable[[str], str] | None) -> str:
    return label if show is None else show(label)


def run(step: Step | None, n: int) -> int:
    if step is None:
        return -1
    return step(n)


class Handler:
    step: Step | None

    def __init__(self, step: Step | None) -> None:
        self.step = step

    def ready(self) -> bool:
        return self.step is not None


def main() -> None:
    held = pick(True)
    print(held is None, held is not None, held == None, pick(False) is None)
    print(run(double, 4), run(checked, 5), run(None, 6))
    print(shown("a", None), shown("b", lambda text: text + "!"))
    print(Handler(checked).ready(), Handler(None).ready())


main()
