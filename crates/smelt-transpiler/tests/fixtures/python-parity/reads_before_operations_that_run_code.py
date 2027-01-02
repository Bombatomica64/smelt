from typing import Any, Iterator

class Box:
    def __init__(self) -> None:
        self.n = 1
        self.items = [1, 2, 3]

box = Box()

def steps() -> Iterator[int]:
    box.n += 1
    box.items[0] = box.n * 10
    yield box.n
    yield 0

class Counter:
    def __call__(self, by: int) -> int:
        box.n += by
        box.items[0] = box.n
        return box.n
    def __len__(self) -> int:
        box.n += 1
        return 3
    def __contains__(self, x: object) -> bool:
        box.n += 1
        return True
    def __add__(self, other: int) -> int:
        box.n += other
        return box.n

def pair(a: int, b: object) -> None:
    print(a, b)

pair(box.n, next(steps()))
pair(box.items[0], next(steps()))
pair(box.n, len(list(steps())))
pair(box.items[0], sum(steps()))
c: Any = Counter()
pair(box.n, c(2))
pair(box.items[0], c(2))
pair(box.n, len(c))
pair(box.n, 1 in c)
pair(box.n, c + 1)
k = Counter()
pair(box.n, k(2))
pair(box.items[0], k(2))
pair(box.n, len(k))
pair(box.n, 1 in k)
pair(box.n, k + 1)
