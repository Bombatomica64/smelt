"""Names that hold values of several types, one after the other."""

import sys


def last(names: list[str]) -> str:
    y = 7
    for y in names:
        print("in the loop", y.upper())
    return str(y)


def total(rows: list[tuple[str, float]]) -> str:
    key = None
    size = 0
    for key, size in rows:
        print(key, size + 0.5)
    return f"{key} {size}"


def kept(numbers: list[int]) -> int:
    n = 5
    for n in numbers:
        pass
    return n * 2


print(last([]), last(["a", "b"]))
print(total([]), total([("x", 1.5)]))
print(kept([]), kept([1, 2]))

y = 7
for y in [name for name in ["a"] if name == "b"]:
    print("never")
print(y)
for y in ["c", "d"]:
    print(y * 2)
print(y)

count = None


def shown() -> str:
    if count is None:
        return "none"
    return str(count + 1)


print(shown())
count = 4
print(shown())
count = count + 1
print(shown())

if len(sys.argv) < 9:
    MODE = "few"
else:
    MODE = "many"


def mode() -> str:
    return MODE.upper()


print(mode())


def at() -> str:
    return f"{place}: {word}"


for place, word in enumerate(["x", "y"]):
    print(at())
print(at())

size = 1


def sized() -> str:
    return str(size)


print(sized())
size = "big"
print(size.upper(), sized())


def step() -> None:
    global size
    size = len(str(size))


step()
print(size)

size = "x"
step()
print(size, [size, 2], size == 1)
kept_size = size
print(kept_size)
size = 20
size += 1
print(size + 1)
