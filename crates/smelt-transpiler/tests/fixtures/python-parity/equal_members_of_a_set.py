from typing import Any


def main() -> None:
    a: set[Any] = {1.0, 2.5, "x"}
    b: set[Any] = {1, "x"}
    c: set[Any] = {True}
    print(a & c, c & a, len(a & b), [type(v).__name__ for v in b & {1.0}])
    a &= c
    print(a)
    d: set[Any] = {1.0, 3}
    d.intersection_update([1])
    print(d, {1.0, 7.5}.intersection([1]), c.intersection([1.0, 1]))


main()
