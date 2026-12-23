from typing import TypeVar

T = TypeVar("T")


class Tally:
    def __init__(self) -> None:
        self.count = 0


def store(v: T, index: dict[str, T], seen: list[T]) -> None:
    index["key"] = v
    seen[0] = v


def three(
    v: T, seen: list[T], names: list[str], index: dict[str, list[T]], tally: Tally
) -> int:
    seen.append(v)
    names.append("n")
    index["all"] = seen
    tally.count += 1
    tally = Tally()
    return len(names)


def both(v: T, index: dict[str, T], seen: list[T]) -> None:
    store(v, index, seen)
    seen.append(v)


def main() -> None:
    words: list[str] = ["first"]
    index: dict[str, str] = {}
    store("value", index, words)
    print(words, index)
    both("other", index, words)
    print(words, index)
    numbers: list[int] = [1]
    lists: dict[str, list[int]] = {}
    tally = Tally()
    print(three(7, numbers, words, lists, tally))
    print(numbers, words, lists, tally.count)


main()
