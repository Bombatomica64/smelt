from collections.abc import Callable
from typing import TypeVar
T = TypeVar("T")
R = TypeVar("R")
def each(xs: list[T], f: Callable[[T], R]) -> list[R]:
    return [f(x) for x in xs]
def pairs(xs: list[T], f: Callable[[T, T], R]) -> list[R]:
    return [f(a, b) for a, b in zip(xs, xs[1:])]
nums = [3, 2**70, -4]
print(each(nums, lambda n: n + 1), each(nums, lambda n: n * n), each(nums, lambda n: -n), each(nums, lambda n: n > 1), each(nums, lambda n: n == 3))
print(pairs(nums, lambda a, b: a + b), pairs(nums, lambda a, b: a < b), pairs(nums, lambda a, b: a == b), pairs(nums, lambda a, b: a // b), pairs(nums, lambda a, b: max(a, b)))
print(each(nums, lambda n: n + 0.5), each(nums, lambda n: 0.5 < n), each(nums, lambda n: str(n)), each(nums, lambda n: f"{n:>5}"), each(nums, lambda n: "y" if n else "n"))
words = ["b", "a", "cc"]
print(pairs(words, lambda a, b: a < b), pairs(words, lambda a, b: a == b), pairs(words, lambda a, b: a + b), each(words, lambda w: w * 2), each(words, lambda w: "a" in w))
tups = [(1, "a"), (1, "b"), (0, "c")]
print(pairs(tups, lambda a, b: a < b), pairs(tups, lambda a, b: a == b), each(tups, lambda t: t[0] + 1), pairs(tups, lambda a, b: a + b))
sets = [{1, 2}, {2, 3}]
print(pairs(sets, lambda a, b: a & b), pairs(sets, lambda a, b: sorted(a | b)), pairs(sets, lambda a, b: a < b), pairs(sets, lambda a, b: a - b), pairs(sets, lambda a, b: a == b))
lists = [[1, 2], [3]]
print(pairs(lists, lambda a, b: a + b), pairs(lists, lambda a, b: a < b), pairs(lists, lambda a, b: a == b), each(lists, lambda l: l * 2))
floats = [1.5, 2.0]
print(pairs(floats, lambda a, b: a + b), each(floats, lambda f: f > 1.7))
dicts = [{"a": 1}, {"b": 2}]
print(pairs(dicts, lambda a, b: a | b), pairs(dicts, lambda a, b: a == b))
opts = [1, None]
print(each(opts, lambda o: o is None), pairs(opts, lambda a, b: a == b), each(opts, lambda o: 0 if o is None else o + 1))
