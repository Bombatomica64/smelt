"""Generators and deques of a type parameter, which only hand items on."""

from collections import deque
from collections.abc import Generator, Iterator


def each[T](items: list[T]) -> Iterator[T]:
    for item in items:
        yield item


print(list(each([1, 2])), list(each(["a", ""])), list(each([None, 1])))


def chunks[T](items: list[T], size: int) -> Generator[list[T], None, int]:
    for start in range(0, len(items), size):
        yield items[start : start + size]
    return len(items)


print(list(chunks([1, 2, 3], 2)), list(chunks(["a"], 2)))


def last[T](items: list[T], size: int) -> list[T]:
    kept: deque[T] = deque(maxlen=size)
    for item in items:
        kept.append(item)
    return list(kept)


print(last([1, 2, 3], 2), last(["a", "b"], 5), last([1.5], 0))


def turned[T](items: list[T], front: T) -> tuple[list[T], int]:
    kept: deque[T] = deque(items)
    kept.appendleft(front)
    kept.extend(items)
    kept.extendleft(items)
    kept.rotate(1)
    kept.reverse()
    kept[0] = front
    size = len(kept)
    kept.pop()
    return list(kept), size


print(turned([1, 2], 9), turned(["a"], "z"))


def emptied[T](items: list[T]) -> int:
    kept: deque[T] = deque(items)
    kept.clear()
    return len(kept)


print(emptied([1, 2]))

shared = [[1], [2]]
for inner in each(shared):
    inner.append(0)
for inner in last(shared, 1):
    inner.append(7)
print(shared)
