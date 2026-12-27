"""Names and values read beside a call that binds them again, in each direction
in which the lowered form changes the order."""

from collections.abc import Callable


class Store:
    def __init__(self, name: str) -> None:
        self.name = name
        self.kept: dict[int, int] = {}

    def __getitem__(self, at: int) -> int:
        print("  get", self.name, at)
        return self.kept.get(at, 0)

    def __setitem__(self, at: int, value: int) -> None:
        print("  set", self.name, at, value)
        self.kept[at] = value

    def __contains__(self, at: int) -> bool:
        print("  has", self.name, at)
        return at in self.kept


first = Store("first")
second = Store("second")
store = first
place = 1
word = "old"
pair = (1, 2)
words = ["a"]
FIXED = 5


def reset() -> None:
    global store, place, word, pair, words
    store, place, word, pair, words = first, 1, "old", (1, 2), ["a"]


def swap(answer: int) -> int:
    global store, place
    store, place = second, 7
    return answer


def chosen() -> Store:
    global place
    place = 9
    return first


def two() -> tuple[str, float]:
    global word, pair, words
    word, pair, words = "new", (8, 9), ["b"]
    return ("s", 2.5)


# The value of a store binds the object and the index again; then the object
# binds the value again, and the index does.
store[place] = swap(5)
reset()
store[place] += swap(6)
reset()
chosen()[2] = place
reset()
first[swap(3)] = place
reset()
first[FIXED] = swap(8)
# So does a method of a list.
numbers = [20, 21, 22, 23]
first[numbers.pop()] = numbers.pop()
print(numbers.pop() in first, numbers)

# `x in thing`: the asked value binds the searched one, and the other way.
reset()
print(swap(1) in store)
reset()
print(place in chosen(), place not in chosen())


def joined(a: str, b: str, c: float) -> str:
    return f"{a} {b} {c}"


def five(a: int, b: int, c: str, d: float, e: str) -> str:
    return f"{a} {b} {c} {d} {e}"


def grown(a: list[str], b: str, c: float) -> list[str]:
    a.append(f"{b}{c}")
    return a


# A name before `*two()`, which binds it again; a tuple unpacked before it; a
# name after it; a list that the function called changes.
reset()
print(joined(word, *two()))
reset()
print(five(*pair, *two(), word))
reset()
print((word, *two(), word), [word, *two()])
reset()
kept = words
print(grown(words, *two()), kept, words)


def listed() -> list[str]:
    print("  listed")
    return ["x"]


def told(name: str) -> tuple[str, str]:
    print("  told", name)
    words.append(name)
    return (name, "!")


def measured(items: list[str]) -> str:
    print("  measured")
    return str(len(items))


def same[T](items: list[T]) -> list[T]:
    print("  same")
    return items


def sized(items: list[int], a: str, b: str) -> str:
    items.append(1)
    return f"{items[0]} {a} {b}"


# A list walked before a later tuple is made, and what takes an empty list.
reset()
print(sized(same([]), *told("x")), sized([], *told("w")))
reset()
print([*words, *listed(), *told("z"), *words])
print([measured([]), *told("y")])
print((first.kept[3], *(swap(4), 1), place))


def named(a: int, b: int, c: int) -> str:
    return f"{a} {b} {c}"


class Task[**P]:
    def __init__(self, work: Callable[P, str]) -> None:
        self.work = work

    def run(self, *args: P.args, **kwargs: P.kwargs) -> str:
        return self.work(*args, **kwargs)


# Arguments by name, written in another order than the parameters.
task = Task(named)
reset()
print(task.run(c=place, b=2, a=swap(1)))
reset()
print(task.run(c=swap(3), b=2, a=place))
reset()
print(task.run(place, c=FIXED, b=swap(2)))


def maker() -> Callable[[int, str], str]:
    global place, word
    place, word = 40, "made"
    return lambda number, text: f"{text}{number}"


def applied[**P](
    label: str, work: Callable[P, str], *args: P.args, **kwargs: P.kwargs
) -> str:
    return label + work(*args, **kwargs)


# The callable is evaluated for its type: after the label before it.
reset()
print(applied(word + ".", maker(), place, word), applied(word, maker(), 1, "k"))


LOG: list[str] = []


def logged(name: str) -> str:
    LOG.append(name)
    return name


def shown(at: int, name: str) -> str:
    return f"{name}{at}"


class Makers:
    def __init__(self) -> None:
        self.label = "old"

    def made(self) -> Callable[[int, str], str]:
        LOG.append("made")
        self.label = "new"
        return shown


# A method answers it: only evaluating the call tells its type.
makers = Makers()
print(applied(logged("a"), makers.made(), 1, "x"), LOG)
makers.label = "old"
print(applied(makers.label, makers.made(), 2, logged("y")), LOG)


def counted() -> str:
    """The same of a local that a function inside binds again."""
    at = 1
    fixed = 2

    def move() -> int:
        nonlocal at
        at = 6
        return 10

    def moved() -> tuple[int, int]:
        nonlocal at
        at = 3
        return (at, 4)

    first[at] = move()
    first[fixed] = move()
    at = 1
    said = named(at, *moved())
    return f"{said} {(at, *moved(), fixed)}"


print(counted())
print(sorted(first.kept.items()), sorted(second.kept.items()))
