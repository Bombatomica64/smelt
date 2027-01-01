"""Delegation to another generator with `yield from`.

What is thrown into a generator, `close()` included, reaches the generator it
delegates to first, and then the `try` around its own `yield from`. The expression
is what the other one returned, whatever this one returns.
"""

from collections.abc import Generator, Iterator


class Node:
    def __init__(self, name: str) -> None:
        self.name = name


def number() -> Generator[int, None, int]:
    yield 1
    yield 2
    return 5


def guarded() -> Generator[int, None, int]:
    try:
        yield 1
        yield 2
    finally:
        print("  guarded closed")
    return 5


def node() -> Generator[int, None, Node]:
    yield 3
    return Node("n")


def maybe(full: bool) -> Generator[int, None, int | None]:
    yield 4
    if full:
        return 6
    return None


def plain() -> Iterator[int]:
    yield 7


def returns_text() -> Generator[int, None, str]:
    first = yield from number()
    second = yield from node()
    third = yield from maybe(True)
    fourth = yield from maybe(False)
    fifth = yield from plain()
    print("  answers", first + 1, second.name, third, fourth, fifth)
    return second.name


def returns_optional() -> Generator[int, None, int | None]:
    return (yield from number())


def returns_union() -> Generator[int, None, int | str]:
    done: int | str = yield from number()
    return done


def returns_nothing() -> Generator[int, None, None]:
    print("  done", (yield from number()))


def answer[T](steps: Generator[int, None, T]) -> None:
    seen: list[int] = []
    while True:
        try:
            seen.append(next(steps))
        except StopIteration as stop:
            print(seen, stop.value)
            return


print("values")
answer(returns_text())
answer(returns_optional())
answer(returns_union())
answer(returns_nothing())


def over_number() -> Generator[int, None, int | str]:
    try:
        return (yield from number())
    except ValueError as error:
        print("  held", error)
        yield 9
        return "held"
    finally:
        print("  over closed")


def over_guarded() -> Generator[int, None, str]:
    try:
        done = yield from guarded()
        print("  not reached", done)
    finally:
        print("  over closed")
    return "s"


def over_list() -> Generator[int, None, None]:
    try:
        yield from [1, 2]
        print("  not reached")
    except ValueError as error:
        print("  held", error)
        yield 9
    finally:
        print("  over closed")


def over_text() -> Generator[str, None, None]:
    try:
        yield from "ab"
    finally:
        print("  over closed")


def closed[Y, T](source: Generator[Y, None, T]) -> None:
    print(next(source))
    source.close()
    print(list(source))


def thrown[T](source: Generator[int, None, T], error: Exception) -> None:
    print(next(source))
    try:
        print(source.throw(error))
    except KeyError as raised:
        print("out", raised)
    print(list(source), next(source, -1))


print("close")
closed(over_number())
closed(over_guarded())
closed(over_list())
closed(over_text())
closed(number())

print("throw")
thrown(over_number(), ValueError("x"))
thrown(over_list(), ValueError("x"))
thrown(over_guarded(), KeyError("k"))
thrown(number(), KeyError("k"))


def total() -> Generator[int, int, int]:
    held = 0
    while True:
        got = yield held
        if got < 0:
            return held
        held += got


def sums() -> Generator[int, int, None]:
    first = yield from total()
    second = yield from total()
    print("  sums", first, second)


print("send")
adding = sums()
print(next(adding), adding.send(2), adding.send(3), adding.send(-1), adding.send(9))
try:
    adding.send(-1)
except StopIteration as stop:
    print("stopped", stop.value)
