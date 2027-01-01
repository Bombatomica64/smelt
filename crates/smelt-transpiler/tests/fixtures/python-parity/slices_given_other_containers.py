"""A slice takes the items of what it is given, each as it is."""

from collections.abc import Iterable, Sequence

rows: list[Sequence[int]] = [[1, 1], [2]]
rows[0:1] = [(7, 7), (8,)]
print(rows, len(rows[0]))
more: list[Iterable[int]] = [{1}]
more[len(more) :] = [[2, 2]]
more += [range(3)]
more.insert(0, (9, 9))
for each in more:
    print(each, sum(each))
grid: list[Sequence[int]] = [[1]]
grid[1:] = ((n, n) for n in range(2))
grid[:0] = ([5], (6,))
print(grid)
numbers = [1, 2, 3]
numbers[1:1] = (8, 9)
numbers[:1] = (n * n for n in range(3))
numbers[::2] = [0] * 4
print(numbers)
