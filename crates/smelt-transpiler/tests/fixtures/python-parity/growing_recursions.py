"""Recursions that call a generic function at a larger type each time."""


def depth[T](value: T, n: int) -> int:
    """Wrap the value once more in each call."""
    if n >= 3:
        return n
    return depth([value], n + 1)


def even[T](value: T, n: int) -> str:
    """Take turns with `odd`, which pairs the value."""
    return "even" if n == 0 else odd((value, n), n - 1)


def odd[T](value: T, n: int) -> str:
    """Take turns with `even`."""
    return "odd" if n == 0 else even(value, n - 1)


def last[T](values: list[T], at: int) -> T:
    """Call itself at its own type: one instance is enough."""
    return values[at] if at == len(values) - 1 else last(values, at + 1)


print(depth(1, 0), depth("a", 1))
print(even("x", 4), even(2.5, 3))
print(last([1, 2, 3], 0) + 1, last(["a", "b"], 0).upper())
