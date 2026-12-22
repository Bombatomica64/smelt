from collections.abc import Callable


def positive(n: int) -> bool:
    return n > 0


def negate(n: int) -> bool:
    return n < 0


def pick(flag: bool) -> Callable[[int], bool] | None:
    return positive if flag else None


def main() -> None:
    a = positive
    handlers = [positive, negate]
    print(a is positive, a == negate, pick(True) is positive, pick(False) == positive)
    print(a in handlers, a in (negate, positive), handlers.index(negate), handlers.count(a))
    handlers.remove(positive)
    print(len(handlers), handlers[0] is negate)


main()
