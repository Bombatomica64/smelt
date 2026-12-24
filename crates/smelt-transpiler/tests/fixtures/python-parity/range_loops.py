"""A loop over `range(...)` counts, and a `range` elsewhere is a sequence."""

from collections.abc import Callable

BOUNDS = [-4, -1, 0, 1, 3, 7]
STEPS = [-5, -2, -1, 1, 2, 3, 10]


def every_shape() -> None:
    for start in BOUNDS:
        for stop in BOUNDS:
            for step in STEPS:
                forward: list[int] = []
                for i in range(start, stop, step):
                    forward.append(i)
                backward: list[int] = []
                for i in reversed(range(start, stop, step)):
                    backward.append(i)
                if forward:
                    print(start, stop, step, forward, backward)
                elif backward:
                    print("not empty", backward)


def constant_steps(n: int) -> None:
    print([i for i in range(n)], [i for i in range(2, n)], [i for i in range(n, -1, -2)])
    print([i for i in reversed(range(n))], [i for i in reversed(range(n, 0, -3))])
    print([i for i in reversed(range(5, 2))], [i for i in range(-3)], [i * j for i in range(3) for j in range(i)])
    total = 0
    for i in range(1, n + 1):
        if i % 2:
            continue
        if i > 5:
            break
        total += i
    else:
        total = -1
    print(total)
    for i in range(n):
        pass
    else:
        print("ran out")


def last_value(n: int) -> None:
    for i in range(3):
        pass
    print(i)
    for i in range(10, 0, -4):
        i = i * 100
    print(i)
    try:
        for late in range(n):
            pass
        print(late)
    except UnboundLocalError as error:
        print(error)


def bounds_are_read_once() -> None:
    n = 3
    for i in range(n):
        n += 10
        i += 5
        print(i, n)
    step = 2
    for i in range(0, 7, step):
        step = 100
        print(i)


def noisy(value: int) -> int:
    print("read", value)
    return value


def order() -> None:
    for i in range(noisy(0), noisy(4), noisy(3)):
        print(i)
    for i in reversed(range(noisy(0), noisy(4), noisy(3))):
        print(i)


def zero_step(step: int) -> None:
    try:
        for i in range(0, 3, step):
            print("never", i)
    except ValueError as error:
        print(error)
    try:
        for i in reversed(range(0, 3, step)):
            print("never", i)
    except ValueError as error:
        print(error)


def huge(limit: int) -> None:
    for i in range(limit):
        if i == 2:
            break
    print(i)
    for i in reversed(range(limit)):
        break
    print(i)
    for i in range(2**70, 2**70 + 3):
        print(i)
    for i in range(9223372036854775806, 9223372036854775809):
        print(i)
    for i in range(-9223372036854775807, -9223372036854775810, -1):
        print(i)
    for i in range(0, 2**80, 2**79):
        print(i)
    for i in reversed(range(0, 2**80, limit)):
        print(i)
        break


def stored() -> None:
    evens = range(0, 10, 2)
    print(len(evens), 4 in evens, 5 in evens, evens[1], evens[-1], sum(evens))
    for i in evens:
        print(i, end=" ")
    for i in evens:
        print(i, end=" ")
    print(list(range(4)), list(reversed(range(4))), sum(range(5)), max(range(3, 9)))
    print([(i, x) for i, x in enumerate(range(5, 8))], [a * b for a, b in zip(range(3), range(1, 4))])


def paired(limit: int, step: int) -> None:
    for at, number in enumerate(range(3, limit, step), 1):
        if at == 3:
            break
        print(at, number)
    for left, right in zip(range(limit), reversed(range(2**70))):
        if left == 2:
            break
        print(left, right)
    for number, letter in zip(range(noisy(5), noisy(1), noisy(-1)), "abc"):
        print(number, letter)
    try:
        for at, number in enumerate(range(0, limit, step - step)):
            print("never", at, number)
    except ValueError as error:
        print(error)


def closures() -> None:
    calls: list[Callable[[], int]] = []
    for i in range(3):
        calls.append(lambda: i)
    print([call() for call in calls])


def main() -> None:
    every_shape()
    constant_steps(7)
    constant_steps(0)
    last_value(0)
    last_value(2)
    bounds_are_read_once()
    order()
    zero_step(0)
    huge(10**12)
    stored()
    paired(10**12, 4)
    closures()


main()
