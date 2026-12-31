"""A value that is one of several sequences is read and written at a position."""

from collections import deque

Read = list[int] | tuple[int, ...] | range | deque[int]


def read(xs: Read) -> None:
    print(
        xs[0],
        xs[-1],
        [xs[i] for i in range(len(xs))],
        xs.index(4),
        xs.count(3),
        list(reversed(xs)),
    )
    try:
        print(xs[9])
    except IndexError as error:
        print("raised", error)


def part(xs: list[int] | tuple[int, ...] | range | str) -> None:
    print(xs[1:], xs[::-1], len(xs[:1]))


def write(xs: list[int] | deque[int]) -> None:
    xs.append(6)
    xs[0] = 8
    xs[1] += 1
    xs.extend([1, 1])
    xs.remove(1)
    del xs[0]
    print(xs, xs.pop(), xs)


def store(names: list[str] | dict[int, str]) -> None:
    names[0] = "new"
    print(names, names[0], 0 in names)


for one in ([3, 4, 5], (3, 4, 5), range(3, 6), deque([3, 4, 5])):
    read(one)
part([3, 4, 5])
part((3, 4, 5))
part(range(3, 6))
part("abc")
numbers = [3, 4, 5]
write(numbers)
write(deque(numbers))
print(numbers)
store(["old"])
store({1: "old"})
queue = deque([1, 2, 3])
del queue[-1]
print(
    queue,
    list(reversed(queue)),
    list(reversed({1: "a", 2: "b"})),
    [x for x in reversed(range(3))],
)
try:
    del queue[5]
except IndexError as error:
    print("raised", error)


def grown(xs: list[int] | tuple[int, ...]) -> list[int]:
    seen: list[int] = []
    for x in xs:
        seen.append(x)
        if isinstance(xs, list) and len(xs) < 4:
            xs.append(x + 1)
    return seen


def grown_beside(xs: list[int] | tuple[str, ...]) -> list[int | str]:
    seen: list[int | str] = []
    for x in xs:
        seen.append(x)
        if isinstance(xs, list) and len(xs) < 4:
            xs.append(len(xs))
    return seen


print(grown([1]), grown((1,)))
print(grown_beside([1]), grown_beside(("a",)))
