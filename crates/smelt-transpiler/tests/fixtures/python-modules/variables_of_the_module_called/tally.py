"""Functions copied for a type that use this module's variables."""

from collections.abc import Callable, Sequence

count = 0
label = "tally"


def add[T: (int, str)](value: T) -> T:
    global count
    count += 1
    print(label, count, value)
    return value + value


def last[T](values: Sequence[T]) -> T:
    global count
    count += 10
    print(label, count, len(values))
    return values[-1]


def counted[**P](of: Callable[P, int], *args: P.args, **kwargs: P.kwargs) -> int:
    global count
    count += of(*args, **kwargs)
    print(label, count)
    return count


def total() -> int:
    return count
