# Where a generated program differs from CPython

A Python program must print what `python3` prints. This page lists the exceptions the project owner decided on. A
difference that is not listed here is a bug.

## An `int` or a `bool` where a `float` is declared

Decided on 2026-12-22.

```python
def show(x: float) -> None:
    print(x)

show(3)      # CPython: 3       generated: 3.0
show(True)   # CPython: True    generated: 1.0
```

Python's type checkers accept an `int` for a declared `float`, and CPython keeps the `int`. The generated program stores
the `f64` the value equals, as a port written by hand would: a parameter, a variable, a field, or an item of a list,
dictionary, set or tuple declared `float` is an `f64`.

- The numbers are equal, so comparisons and arithmetic give the same result. The text differs (`3.0`), and so does a test
  of the class: `isinstance(x, int)` is `False`.
- An `int` too large for a `float` raises `OverflowError: int too large to convert to float` where it is stored, as
  `float(n)` does. CPython raises it where the value first meets a `float`, or never.
- An `int` past 2**53 rounds to the nearest `float`, as `float(n)` does.
- A type parameter that a call gives an `int` and a `float` is `float`: with `def pair(a: T, b: T) -> list[T]`,
  `pair(1, 2.5)` is `[1.0, 2.5]`.
- A union goes in arm by arm: the `int` of an `int | str` in a slot for `float | str` is the `float`, the `str` itself.
- A slot that names `int` (`int | float`) takes the `int` itself, and an unannotated `[1, 2.5]` keeps its `1`.

Fixtures: `int_in_a_float_slot`, `int_in_a_float_union`. A `.stdout` is what the generated program prints and a `.cpython.stdout` what
`python3` prints.
