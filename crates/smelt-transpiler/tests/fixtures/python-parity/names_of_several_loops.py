"""One name bound by several loops, or stored again before a call."""


def last(names: list[str], counts: list[int]) -> None:
    for item in names:
        pass
    for item in counts:
        pass
    print(item)


def three(names: list[str], counts: list[int], sizes: list[float]) -> str:
    for item in names:
        print("name", item.upper())
    for item in counts:
        print("count", item + 1)
    for item in sizes:
        print("size", item / 2)
    return repr(item)


last(["a", "b"], [])
last(["a"], [1])
last([], [3])
try:
    last([], [])
except UnboundLocalError as error:
    print("UnboundLocalError:", error)
print(three(["a"], [], []), three(["a"], [2], []), three(["a"], [2], [0.5]))

for entry in ["x", "y"]:
    print(entry.upper())
nothing: list[int] = []
for entry in nothing:
    print(entry + 1)
print(entry)



def summed(rows: list[int], others: list[int]) -> int:
    factor = 7
    made = (row * factor for row in rows)
    for factor in others:
        pass
    return sum(made)


print(summed([1, 2], []), summed([1, 2], [3]))
