from collections.abc import Callable

Step = Callable[[int], int]


def double(n: int) -> int:
    return n * 2


def checked(n: int) -> int:
    if n < 0:
        raise ValueError("negative")
    return n


def label(names: dict[Step, str], step: Step) -> str:
    if step in names:
        return names[step]
    return names.get(step, "none")


def drop(names: dict[Step, str], step: Step) -> str:
    return names.pop(step)


def known(steps: set[Step], step: Step) -> bool:
    return step in steps


def keys() -> None:
    names: dict[Step, str] = {double: "double", checked: "checked"}
    names[checked] = "again"
    print(len(names), names[checked], names.get(double), label(names, checked), checked in names)
    print(drop(names, checked), label(names, checked), len(names))
    try:
        print(names[checked])
    except KeyError:
        print("absent")
    names[checked] = "third"
    print(names.pop(checked), len(names))
    try:
        print(names.pop(checked))
    except KeyError:
        print("absent")
    steps: set[Step] = {checked, checked}
    print(len(steps), known(steps, checked), known(steps, double))
    steps.discard(checked)
    print(len(steps))


keys()
