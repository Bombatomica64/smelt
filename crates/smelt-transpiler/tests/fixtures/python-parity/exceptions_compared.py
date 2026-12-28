class Boom(Exception):
    def __init__(self, code: int) -> None:
        super().__init__(f"code {code}")
        self.code = code


class Worse(Boom):
    pass


class Other(ValueError):
    pass


class Holder:
    def __init__(self) -> None:
        self.seen: list[BaseException] = []
        self.last: BaseException | None = None
        self.boom: Boom | None = None

    def keep(self, e: BaseException) -> None:
        self.seen.append(e)
        self.last = e


def among(e: BaseException, all: list[BaseException]) -> bool:
    return e in all


def same(a: BaseException, b: BaseException) -> bool:
    return a is b


first = Boom(1)
twin = Boom(1)
h = Holder()
h.keep(first)
print(h.seen[0] is first, first is h.seen[0], h.seen[0] is twin, twin is h.seen[0])
print(h.seen[0] is not first, first is not h.seen[0], h.seen[0] is not twin)
print(h.seen[0] == first, first == h.seen[0], h.seen[0] != twin, twin != h.seen[0])
print(first in h.seen, twin in h.seen, first not in h.seen, twin not in h.seen)
print(h.last is first, first is h.last, h.last is twin, h.last is not first, h.last == first)
print(h.boom is h.last, h.boom is h.seen[0], h.seen[0] is h.boom, h.boom is not h.last)
h.boom = first
print(h.boom is h.last, h.boom is h.seen[0], h.seen[0] is h.boom, h.boom == h.seen[0])
h.last = None
print(h.last is first, h.boom is h.last, h.last is None, h.boom is None)
worse = Worse(2)
h.keep(worse)
other = Other("o")
h.keep(other)
print([e is worse for e in h.seen], [other is e for e in h.seen])
print(among(worse, h.seen), among(twin, h.seen), same(worse, h.seen[1]), same(worse, first))
builtin: list[BaseException] = [ValueError("v"), first]
print(first == builtin[0], first == builtin[1], builtin.index(first), builtin.count(first))
try:
    raise Boom(9)
except Boom as b:
    h.keep(b)
    print(b is h.seen[3], h.seen[3] is b, b is h.last, b.code)
try:
    print([1][4])
except IndexError as e:
    h.keep(e)
    print(e is h.seen[4], e is first, e == first, first == e, e in h.seen)
