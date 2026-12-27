"""A test of an attribute no longer holds after a method Python calls itself."""

from collections.abc import Callable, Sized


class Holder:
    def __init__(self) -> None:
        self.word: str | None = "abc"


class Emptying:
    """Takes the word away whatever it is asked."""

    def __init__(self, holder: Holder) -> None:
        self.holder = holder

    def __len__(self) -> int:
        self.holder.word = None
        return 3

    def __eq__(self, other: object) -> bool:
        self.holder.word = None
        return True

    def __hash__(self) -> int:
        self.holder.word = None
        return 1

    def __str__(self) -> str:
        self.holder.word = None
        return "emptying"

    def __bool__(self) -> bool:
        self.holder.word = None
        return True

    def __contains__(self, key: int) -> bool:
        self.holder.word = None
        return True

    def __getitem__(self, key: int) -> int:
        self.holder.word = None
        return key

    def __enter__(self) -> int:
        self.holder.word = None
        return 1

    def __exit__(self, kind: object, error: object, trace: object) -> None:
        self.holder.word = "back"


def any_length(holder: Holder, thing: Sized) -> None:
    if holder.word is not None:
        found = len(thing)
        print(found, holder.word.upper())


def any_equality(holder: Holder, thing: object) -> None:
    if holder.word is not None:
        found = thing == 3
        print(found, holder.word.upper())


def any_hash(holder: Holder, thing: object) -> None:
    if holder.word is not None:
        found = hash(thing)
        print(found, holder.word.upper())


def any_text(holder: Holder, thing: object) -> None:
    if holder.word is not None:
        found = str(thing)
        print(found, holder.word.upper())


def any_member(holder: Holder, thing: object) -> None:
    if holder.word is not None:
        found = thing in {1, 2}
        print(found, holder.word.upper())


def own_length(holder: Holder, thing: Emptying) -> None:
    if holder.word is not None:
        found = len(thing)
        print(found, holder.word.upper())


def own_equality(holder: Holder, thing: Emptying) -> None:
    if holder.word is not None:
        found = thing == thing.holder
        print(found, holder.word.upper())


def own_text(holder: Holder, thing: Emptying) -> None:
    if holder.word is not None:
        found = f"{thing}"
        print(found, holder.word.upper())


def own_truth(holder: Holder, thing: Emptying) -> None:
    if holder.word is not None:
        if thing:
            print("yes")
        print(holder.word.upper())


def own_member(holder: Holder, thing: Emptying) -> None:
    if holder.word is not None:
        found = 4 in thing
        print(found, holder.word.upper())


def own_item(holder: Holder, thing: Emptying) -> None:
    if holder.word is not None:
        found = thing[5]
        print(found, holder.word.upper())


def own_context(holder: Holder, thing: Emptying) -> None:
    if holder.word is not None:
        with thing as found:
            print(found, holder.word.upper())


def untouched(holder: Holder, thing: Emptying) -> None:
    if holder.word is not None:
        print("same", thing.holder is holder, holder.word.upper())


CHECKS: list[tuple[str, Callable[[Holder, Emptying], None]]] = [
    ("any length", any_length),
    ("any equality", any_equality),
    ("any hash", any_hash),
    ("any text", any_text),
    ("any member", any_member),
    ("own length", own_length),
    ("own equality", own_equality),
    ("own text", own_text),
    ("own truth", own_truth),
    ("own member", own_member),
    ("own item", own_item),
    ("own context", own_context),
    ("untouched", untouched),
]

for name, check in CHECKS:
    holder = Holder()
    try:
        check(holder, Emptying(holder))
    except AttributeError as error:
        print(name, error)


def later_in_a_loop(holder: Holder, things: list[object]) -> None:
    if holder.word is not None:
        for thing in things:
            print(holder.word.upper())
            print(thing == 4)


holder = Holder()
try:
    later_in_a_loop(holder, [1, Emptying(holder), 2])
except AttributeError as error:
    print("loop", error)
