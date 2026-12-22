from collections.abc import Callable

Step = Callable[[int], int]


def double(n: int) -> int:
    return n * 2


def checked(n: int) -> int:
    if n < 0:
        raise ValueError("negative")
    return n


def pick(flag: bool) -> Step:
    return checked if flag else double


def maybe(flag: bool) -> Step | None:
    return checked if flag else None


def same(a: Step, b: Step) -> bool:
    return a is b and a == b


def place(steps: list[Step], step: Step) -> int:
    return steps.index(step)


def among(step: Step) -> bool:
    return step in (double, step) and step not in [double]


def label(names: dict[Step, str], step: Step) -> str:
    if step in names:
        return names[step]
    return names.get(step, "none")


def drop(names: dict[Step, str], step: Step) -> str:
    return names.pop(step)


def known(steps: set[Step], step: Step) -> bool:
    return step in steps


class Handler:
    run: Step

    def __init__(self, run: Step) -> None:
        self.run = run


def values() -> None:
    a = checked
    held: Step | None = checked
    print(a is checked, a == checked, a is double, a != double, held is a, held == double)
    print(pick(True) is checked, pick(False) is double, pick(True) == double)
    print(maybe(True) is checked, maybe(True) == a, maybe(False) == checked, maybe(False) is None)
    print(same(checked, checked), same(double, double), same(checked, double), same(pick(True), a))
    print(Handler(checked).run is checked, Handler(double).run is not double)


def lists() -> None:
    steps: list[Step] = [checked]
    steps.append(double)
    steps.append(checked)
    print(steps[0] is checked, steps[0] == steps[2], steps[0] is steps[1])
    print(checked in steps, double in [checked], checked in (double, checked), among(checked))
    print(steps.index(double), steps.count(checked), place(steps, checked), place(steps, double))
    steps.remove(checked)
    print(len(steps), steps[0] is double, steps[1] is checked)
    try:
        [checked].index(double)
    except ValueError:
        print("absent")


def keys() -> None:
    names: dict[Step, str] = {double: "double", checked: "checked"}
    names[checked] = "again"
    print(len(names), names[checked], names.get(double), label(names, checked), checked in names)
    print(drop(names, checked), label(names, checked), len(names))
    try:
        print(names[checked])
    except KeyError:
        print("absent")
    steps: set[Step] = {checked, checked}
    print(len(steps), known(steps, checked), known(steps, double))
    steps.discard(checked)
    print(len(steps))


values()
lists()
keys()
