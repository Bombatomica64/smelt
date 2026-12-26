"""`Hashable` and `Sized` where no call says what the value is: any value, which
answers when the program runs."""

from collections.abc import Callable, Hashable, Sized
from dataclasses import dataclass


def no_call_is_none(x: Hashable) -> bool:
    return x is None


def no_call_len(x: Sized) -> int:
    return len(x)


class Never:
    def keeps(self, key: Hashable, parts: list[Sized]) -> int:
        return hash(key) + sum(len(part) for part in parts)


class Shelf:
    def __init__(self, books: list[str]) -> None:
        self.books = books

    def __len__(self) -> int:
        print("  counting")
        return len(self.books)


@dataclass
class Entry:
    key: Hashable
    held: Sized
    label: Hashable | None = None


def pick(short: bool) -> Sized:
    if short:
        return "abc"
    return [1, 2, 3, 4]


def measure(of: Callable[[Sized], int], value: Sized) -> int:
    return of(value)


def size(x: Sized) -> int:
    return len(x)


def count(*parts: Sized) -> int:
    return sum(len(part) for part in parts)


def seen(key: Hashable, before: list[Hashable]) -> bool:
    return key in before


entries = [Entry(1, "ab"), Entry("k", {1: 2}), Entry((1, "t"), Shelf(["x", "y", "z"]), "named")]
print([len(entry.held) for entry in entries])
print([entry.key == "k" for entry in entries], entries[2].label, entries[0].label)
print(hash(entries[1].key) == hash("k"), hash(entries[0].key))

things: list[Sized] = ["one", (1, 2), {3}, [], range(5)]
print([len(thing) for thing in things], len(things[0]) + 1)
print(len(pick(True)), len(pick(False)))
print(measure(no_call_len, (1, 2, 3)), measure(lambda part: len(part) * 2, "xy"))
print(size([1]), size("four"), size(Shelf(["b"])), count("a", [1, 2], (3, 4, 5)))

table: dict[Hashable, int] = {1: 10, "a": 20, (1, 2): 30}
print(table["a"], table[(1, 2)], 2 in table, seen(1, [2, 1]), seen("b", ["a"]))
alone: Hashable = "word"
print(alone, alone == "word")
wrong: list[object] = [3]
for item in wrong:
    if isinstance(item, Shelf):
        print(len(item))


# A `__len__` may store: what was known before the call is asked again.
class Holder:
    def __init__(self) -> None:
        self.word: str | None = "abc"


class Emptying:
    def __init__(self, holder: Holder) -> None:
        self.holder = holder

    def __len__(self) -> int:
        self.holder.word = None
        return 3


def asked(holder: Holder, things: list[Sized]) -> None:
    for thing in things:
        holder.word = "abc"
        if holder.word is not None:
            found = len(thing)
            try:
                print(found, holder.word.upper())
            except AttributeError as error:
                print(found, error)


def asked_class(holder: Holder, thing: Emptying) -> None:
    holder.word = "abc"
    if holder.word is not None:
        found = len(thing)
        try:
            print(found, holder.word.upper())
        except AttributeError as error:
            print(found, error)


holder = Holder()
asked(holder, ["four", [1, 2], Emptying(holder)])
asked_class(holder, Emptying(holder))
