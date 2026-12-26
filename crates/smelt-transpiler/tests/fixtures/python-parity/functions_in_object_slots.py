from collections.abc import Callable


def halved(n: int) -> int:
    if n % 2:
        raise ValueError("odd")
    return n // 2


def doubled(n: int) -> int:
    return n * 2


typed: list[Callable[[int], int]] = [halved, doubled]
steps: list[object] = [halved, doubled, typed[0], typed[1]]
print(steps[0] is steps[2], steps[1] is steps[3], steps[2] == halved, steps[2] is steps[3])
