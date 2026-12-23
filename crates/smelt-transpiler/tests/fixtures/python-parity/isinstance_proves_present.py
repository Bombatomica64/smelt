from typing import Callable, TypeVar

T = TypeVar("T")


class Named:
    def __init__(self, name: str) -> None:
        self.name = name

    def __repr__(self) -> str:
        return f"Named({self.name})"


def keep(v: T | None, seen: list[T]) -> None:
    if isinstance(v, int):
        seen.append(v)


def keep_several(v: T | None, seen: list[T]) -> None:
    if isinstance(v, (int, str)):
        seen.insert(0, v)


def keep_list(v: T | None, seen: list[T]) -> None:
    if isinstance(v, list):
        seen.append(v)


def keep_named(v: T | None, seen: list[T]) -> None:
    if isinstance(v, Named):
        v.name = v.name + "!"
        seen.append(v)


def store(v: T | None, index: dict[str, T], seen: list[T]) -> None:
    if isinstance(v, str):
        index["key"] = v
        seen[0] = v


def named(v: T | None) -> None:
    if isinstance(v, str):
        found: T = v
        print(found)


def forward(v: T | None, seen: list[T]) -> None:
    if isinstance(v, int) and v > 2:
        only(v, seen)


def only(v: T, seen: list[T]) -> None:
    seen.append(v)


def kept(items: list[T | None]) -> list[T]:
    out: list[T] = []
    for item in items:
        if not isinstance(item, int):
            continue
        out.append(item)
    return out


def later(v: T | None, seen: list[T]) -> int:
    if isinstance(v, int):
        add: Callable[[], None] = lambda: seen.append(v)
        add()
        add()
    return len(seen)


def again(v: T | None, items: list[T | None], seen: list[T]) -> int:
    missing = 0
    for item in items:
        if isinstance(v, int):
            seen.append(v)
            v = item
            if v is None:
                missing += 1
        else:
            missing += 10
            v = item
    return missing


def main() -> None:
    numbers: list[int] = []
    keep(3, numbers)
    keep(None, numbers)
    keep_several(4, numbers)
    forward(1, numbers)
    forward(5, numbers)
    print(numbers, later(6, numbers), numbers)
    words: list[str] = ["first"]
    keep("no", words)
    keep_several("yes", words)
    index: dict[str, str] = {}
    store("value", index, words)
    store(None, index, words)
    named("found")
    print(words, index)
    rows: list[list[int]] = []
    keep_list([1, 2], rows)
    keep_list(None, rows)
    print(rows)
    ada = Named("ada")
    people: list[Named] = []
    keep_named(ada, people)
    keep_named(None, people)
    print(people, ada, people[0] is ada)
    print(kept([1, None, 2]))
    seen: list[int] = []
    print(again(7, [8, None, 9, 10], seen), seen)


main()
