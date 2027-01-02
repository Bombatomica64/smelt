"""A function has Python's text where a generic body writes it."""

from collections.abc import Callable


def quoted[T](value: T) -> str:
    return f"{value!r}"


def listed[T](values: list[T]) -> str:
    return str(values)


def called[T](function: Callable[[T], str], value: T) -> str:
    return function(value)


def double(number: int) -> int:
    return number * 2


print(quoted(double).startswith("<function"), listed([double])[:10])
print(called(quoted, 5), called(quoted, [1, 2]))
functions = [double]
print(listed(functions)[:10], quoted((1, double))[:13], quoted({"f": functions})[:16])
