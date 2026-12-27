class Steps:
    def __init__(self, name: str, end: bool = False) -> None:
        self.name = name
        self.end = end

    def __enter__(self) -> "Steps":
        print("+", self.name)
        return self

    def __exit__(self, *args: object) -> bool:
        print("-", self.name, len(args), args[1])
        return self.end


def find(items: list[int], wanted: int) -> int:
    for index, item in enumerate(items):
        with Steps(f"i{index}"), Steps(f"j{index}"):
            if item == wanted:
                return index
            if item < 0:
                continue
            if item > 100:
                break
            print("next", item)
    else:
        return -2
    return -1


print(find([1, 2, 3], 2))
print(find([-1, 500, 3], 3))
print(find([1], 7))


def either(flag: bool) -> str:
    with Steps("e", True):
        if flag:
            raise ValueError("lost")
        return "kept"
    return "swallowed"


print(either(True), either(False))


def value_first() -> int:
    n = 1
    with Steps("v") as s:
        n = 2
        s.name = "renamed"
        return n
    return 0


print(value_first())
total = 0
with Steps("t", True):
    total += 1
    raise ValueError("x")
    total += 10
print(total)
with Steps("o"):
    try:
        with Steps("p"):
            raise KeyError("inner")
    except KeyError as e:
        print("handled", e)
    finally:
        print("finally")


class Refused(Steps):
    def __enter__(self) -> "Steps":
        raise RuntimeError("no entry")


try:
    with Steps("first"), Refused("second"):
        print("never")
except RuntimeError as e:
    print("caught", e)


def item(xs: list[int]) -> int:
    with Steps("item"):
        return xs[5]
    return -1


try:
    print(item([1]))
except IndexError as e:
    print("caught", e)


def make(name: str) -> Steps:
    print("make", name)
    return Steps(name)


with make("once"):
    print("body")
try:
    with make("stop"):
        raise KeyboardInterrupt()
except KeyboardInterrupt:
    print("stopped")
