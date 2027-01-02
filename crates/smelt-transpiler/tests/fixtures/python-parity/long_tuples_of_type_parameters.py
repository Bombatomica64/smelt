"""Tuples of seven to twelve items that hold a type parameter, written and compared."""


def week[T](first: T, rest: T) -> tuple[T, T, T, T, T, T, T]:
    return (first, rest, rest, rest, rest, rest, rest)


def year[T](first: T, rest: T) -> tuple[T, T, T, T, T, T, T, T, T, T, T, T]:
    return (first, rest, rest, rest, rest, rest, rest, rest, rest, rest, rest, rest)


def written[T](first: T, rest: T) -> str:
    return f"{week(first, rest)} {year(first, rest)!r}"


def same_week[T](first: T, second: T) -> bool:
    return week(first, second) == week(second, first)


def same_year[T](first: T, second: T) -> bool:
    return year(first, second) != year(second, first)


def mixed[K, V](key: K, value: V) -> tuple[K, V, int, str, K, V, list[V], bool]:
    return (key, value, 1, "one", key, value, [value], True)


def main() -> None:
    print(written(1, 2))
    print(written("a", "b"))
    print(written([1], [2]))
    print(same_week(1, 1), same_week(1, 2), same_week("a", "a"))
    print(same_year(1, 1), same_year(1, 2), same_year("a", "b"))
    print(mixed("k", 2), mixed("k", 2) == mixed("k", 2), mixed(1, "v") == mixed(1, "w"))


main()
