"""Names of a module that are read before a statement binds them."""


def compute() -> int:
    print("computing")
    return 3


def late() -> int:
    return LATE


def word() -> str:
    return WORD


def block() -> int:
    return IN_BLOCK


def names() -> list[str]:
    return NAMES


class Board:
    def size(self) -> int:
        return SIZE * 2


class Holder:
    def __init__(self, name: str) -> None:
        self.name = name

    def other(self) -> str:
        return OTHER.name


def tried(what: str) -> None:
    try:
        if what == "late":
            print(late())
        elif what == "word":
            print(word())
        elif what == "block":
            print(block())
        elif what == "names":
            print(names())
        elif what == "board":
            print(Board().size())
        else:
            print(Holder("first").other())
    except NameError as error:
        print("NameError:", error)


ALL = ["late", "word", "block", "names", "board", "other"]
for each in ALL:
    tried(each)
LATE = compute()
WORD = "said"
SIZE = 21
NAMES = ["a"]
NAMES.append("b")
OTHER = Holder("second")
for each in ALL:
    tried(each)
for number in [1, 2]:
    IN_BLOCK = number * 10
tried("block")

# The read itself stands in the `try`.
if LATE > 5:
    NEVER = 7
try:
    print(NEVER + 1)
except NameError as error:
    print("NameError:", error)


def never() -> int:
    return NEVER


try:
    print(never())
except NameError as error:
    print("NameError:", error)
NEVER = 8
print(never(), NEVER)


def change() -> None:
    global LATE
    LATE += 1


change()
print(late(), LATE)
