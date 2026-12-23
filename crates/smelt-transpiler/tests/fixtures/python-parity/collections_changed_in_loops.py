"""Loops over a dict or set that change it: what is visited, and what raises."""

from collections.abc import Iterator


def filled(size: int) -> dict[str, int]:
    return {f"k{i}": i for i in range(size)}


def resize(d: dict[str, int], key: str, how: str) -> None:
    if how == "delete":
        del d[key]
    elif how == "pop":
        d.pop(key)
    elif how == "add":
        d[key + "+"] = 0
    elif how == "clear":
        d.clear()
    elif how == "update":
        d.update({"u": 1})
    elif how == "setdefault":
        d.setdefault("s", 1)
    elif how == "popitem":
        d.popitem()
    elif how == "replace":
        d[key] = 100


def keys(size: int, how: str) -> None:
    d = filled(size)
    seen: list[str] = []
    try:
        for key in d:
            seen.append(key)
            resize(d, key, how)
        print("keys", size, how, seen, d)
    except RuntimeError as error:
        print("keys", size, how, seen, "raised", error)


for how in ["delete", "pop", "add", "clear", "update", "setdefault", "popitem", "replace", "nothing"]:
    keys(1, how)
    keys(3, how)
    keys(20, how)


def views() -> None:
    d = filled(4)
    try:
        for key, value in d.items():
            if value == 2:
                del d["k0"]
            print(key, value)
    except RuntimeError as error:
        print("items", error)
    try:
        for value in d.values():
            d["z"] = value
    except RuntimeError as error:
        print("values", error)
    try:
        for key in d.keys():
            d.pop(key)
    except RuntimeError as error:
        print("keys", error)
    print(d)


views()


# The size is back to what it was: the loop goes on, up to its first count.
def replaced(size: int) -> None:
    d = filled(size)
    seen: list[str] = []
    try:
        for key in d:
            seen.append(key)
            if len(seen) == 1:
                del d[key]
                d["new"] = -1
        print(size, seen)
    except RuntimeError as error:
        print(size, seen, error)


replaced(1)
replaced(2)
replaced(3)


def again(size: int) -> None:
    d = filled(size)
    seen: list[str] = []
    try:
        for key in d:
            seen.append(key)
            del d[key]
            d[key] = 0
        print(seen)
    except RuntimeError as error:
        print(seen, error)


# With more keys CPython's answer depends on when it compacts the dict, which its
# documentation leaves open ("may raise or fail to iterate over all entries").
again(1)


# The last step checks too, and a loop left by `break` does not.
def last(leave: bool) -> str:
    d = {"only": 1}
    try:
        for key in d:
            d["more"] = 2
            if leave:
                break
        return "ended"
    except RuntimeError as error:
        return str(error)


print(last(True), "|", last(False))


def sets() -> None:
    for how in ["discard", "remove", "add", "clear", "none"]:
        s = {1}
        try:
            for x in s:
                if how == "discard":
                    s.discard(x)
                elif how == "remove":
                    s.remove(x)
                elif how == "add":
                    s.add(x + 1)
                elif how == "clear":
                    s.clear()
            print(how, "ended")
        except RuntimeError as error:
            print(how, error)


sets()


# A copy is what a program loops over in order to change the original.
def copies() -> None:
    d = filled(6)
    for key in list(d):
        if d[key] % 2:
            del d[key]
    for key in list(d.keys()):
        d[key + "'"] = d.pop(key)
    for key, value in list(d.items()):
        d[key] = value + 1
    for key in sorted(d.keys()):
        del d[key]
        break
    print(d)
    s = {1, 2, 3}
    for x in list(s):
        s.discard(x)
    for x in s.copy():
        s.add(x)
    print(len(s))


copies()


# Two loops at once: the inner change is seen by both.
def nested() -> None:
    d = filled(3)
    steps: list[str] = []
    try:
        for a in d:
            for b in d:
                steps.append(a + b)
                if a == "k1" and b == "k1":
                    del d["k0"]
    except RuntimeError as error:
        print(steps, error)
    steps = []
    try:
        for a in d:
            for b in d:
                steps.append(a + b)
            d["inner"] = 1
    except RuntimeError as error:
        print(steps, error)


nested()


class Registry:
    def __init__(self) -> None:
        self.items: dict[str, int] = {"a": 1, "b": 2}
        self.total = 0

    def drop(self, name: str) -> None:
        if name in self.items:
            del self.items[name]

    def count(self, value: int) -> None:
        self.total += value

    def sweep(self) -> str:
        try:
            for name in self.items:
                self.drop(name)
            return "swept"
        except RuntimeError as error:
            return str(error)

    def add_up(self) -> int:
        for value in self.items.values():
            self.count(value)
        return self.total


registry = Registry()
print(registry.add_up(), registry.sweep(), registry.items)


# The change is made by a callback, an alias, and an outer variable.
def with_callback() -> None:
    d = filled(2)
    drop = lambda key: d.pop(key)
    try:
        for key in d:
            drop(key)
    except RuntimeError as error:
        print("callback", error)
    e = filled(2)
    alias = e
    try:
        for key in e:
            alias["x" + key] = 1
    except RuntimeError as error:
        print("alias", error)
    holder = [e]
    try:
        for key in e:
            holder[0].clear()
    except RuntimeError as error:
        print("holder", error)


with_callback()


def comprehensions() -> None:
    d = filled(3)
    try:
        print([d.pop(key) for key in d])
    except RuntimeError as error:
        print("list", error, len(d))
    try:
        print({key: d.setdefault(key + "!", 1) for key in d})
    except RuntimeError as error:
        print("dict", error)
    lazy = (value for value in d.values())
    print(next(lazy))
    d["later"] = 9
    try:
        print(next(lazy))
    except RuntimeError as error:
        print("generator", error)
    early = (key for key in d)
    d["before the first step"] = 0
    try:
        print(next(early))
    except RuntimeError as error:
        print("early", error)


comprehensions()


def walk(d: dict[str, int]) -> Iterator[str]:
    for key in d:
        yield key


def generators() -> None:
    d = filled(3)
    try:
        for key in walk(d):
            print(key)
            d["g"] = 1
    except RuntimeError as error:
        print("walk", error)


generators()


# A loop that fills another collection never raises.
def inverted(d: dict[str, int]) -> dict[int, str]:
    result: dict[int, str] = {}
    seen: set[int] = set()
    for key, value in d.items():
        if value in seen:
            continue
        seen.add(value)
        result[value] = key
    return result


print(inverted({"a": 1, "b": 1, "c": 2}))


# Many deletions, then order, lookups and a loop.
def swept() -> None:
    d = {i: str(i) for i in range(300)}
    for i in range(300):
        if i % 60:
            del d[i]
    d[1] = "again"
    d[240] = "replaced"
    print(d, 2 in d, d[1], len(d))
    print(d.popitem(), list(d.items())[-1])


swept()
