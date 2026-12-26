from collections.abc import Callable, Sequence


def pick[T](xs: Sequence[T], at: int | Callable[[T], bool]) -> T | None:
    if isinstance(at, int):
        return xs[at]
    for x in xs:
        if at(x):
            return x
    return None


def merge[T](a: T, b: T, how: str | Callable[[T, T], T]) -> T:
    if isinstance(how, str):
        return a if how == "first" else b
    return how(a, b)


class Bus[T]:
    def __init__(self) -> None:
        self.listeners: list[Callable[[T], None]] = []

    def listen(self, listener: Callable[[T], None]) -> None:
        self.listeners.append(listener)

    def send(self, value: T) -> None:
        for listener in self.listeners:
            listener(value)


def kept[T](value: T, test: str | Callable[[T], bool], seen: list[object]) -> int:
    seen.append(test)
    return len(seen)


def long(text: str) -> bool:
    return len(text) > 2


def joined(left: str, right: str) -> str:
    return left + right


def odd(n: int) -> bool:
    if n < 0:
        raise ValueError("negative")
    return n % 2 == 1



def armed[T](value: T, test: str | Callable[[T], bool], into: list[object]) -> None:
    into.append(test)


seen: list[object] = [1, "a", 2.5]
print(pick([1, 2, 3], 1), pick(["a", "bcd"], long), pick([2, 4], odd), pick((2, 5), odd))
print(merge(1, 2, "first"), merge("a", "b", joined), merge(1.5, 2.5, max))
print(kept("a", long, seen), kept(1, "always", seen), kept(1, odd, seen))
print(seen[3] is long, seen[3] == long, seen[5] == long)
print(isinstance(seen[3], str), isinstance(seen[4], str))
try:
    print(pick([-1, 2], odd))
except ValueError as error:
    print("refused", error)
bus: Bus[str] = Bus()
got: list[str] = []
bus.listen(got.append)
bus.listen(lambda text: print("heard", text))
held: list[object] = [bus, bus.listeners]
bus.send("one")
print(got, held[0] is bus, held[1] is bus.listeners)
same: list[object] = [long, odd]
armed("a", long, same)
armed(1, odd, same)
print(same[0] is same[2], same[2] is long, same[1] == same[3], same[2] is same[3])
print(odd in same, same.index(odd), len({same[0], same[1], same[2], same[3]}))
